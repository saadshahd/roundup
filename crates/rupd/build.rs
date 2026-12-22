#![allow(
    clippy::disallowed_methods,
    reason = "a build script reads cargo's variables, not the Daemon's"
)]
#[cfg(feature = "ghostty-vt")]
#[path = "../ghostty-vt-sys/build/libdir.rs"]
mod libdir;

use std::{env, error::Error, fs, io::Write, path::PathBuf};

use flate2::{Compression, write::GzEncoder};

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed=build.rs");
    let xterm = "page/vendor/xterm.mjs";
    println!("cargo:rerun-if-changed={xterm}");
    let mut gz = GzEncoder::new(Vec::new(), Compression::best());
    gz.write_all(&fs::read(xterm)?)?;
    fs::write(
        PathBuf::from(env::var("OUT_DIR")?).join("xterm.mjs.gz"),
        gz.finish()?,
    )?;
    #[cfg(feature = "ghostty-vt")]
    libdir::emit(false, true);
    Ok(())
}
