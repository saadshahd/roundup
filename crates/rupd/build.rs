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
    pack("xterm.mjs.gz", &fs::read(xterm)?)?;
    let mut described = Vec::new();
    for method in contracts::describe::describe_all() {
        write!(described, "{}\t", method.name)?;
        serde_json::to_writer(&mut described, &method)?;
        described.push(b'\n');
    }
    pack("methods.gz", &described)?;
    #[cfg(feature = "ghostty-vt")]
    {
        if env::var("CARGO_CFG_TARGET_VENDOR").as_deref() == Ok("apple") {
            println!("cargo:rustc-link-arg=-Wl,-rpath,@executable_path/../Frameworks");
        }
        libdir::emit(false, true);
    }
    Ok(())
}

fn pack(name: &str, bytes: &[u8]) -> Result<(), Box<dyn Error>> {
    let mut gz = GzEncoder::new(Vec::new(), Compression::best());
    gz.write_all(bytes)?;
    let out = PathBuf::from(env::var("OUT_DIR")?).join(name);
    Ok(fs::write(out, gz.finish()?)?)
}
