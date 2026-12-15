#![allow(clippy::disallowed_methods)] // a build script reads cargo's variables, not the Daemon's
//! SB9: the bundled Board library sets, minified and gzipped into one `{ set: file }` object.
use std::{collections::BTreeMap, env, error::Error, fs, io::Write, path::PathBuf};

use flate2::{Compression, write::GzEncoder};
use serde_json::Value;

fn main() -> Result<(), Box<dyn Error>> {
    let root = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let dir = root.join("../../apps/desktop/src/boards/library");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut sets = BTreeMap::new();
    for entry in fs::read_dir(&dir)? {
        let path = entry?.path();
        if path.extension().is_some_and(|e| e == "excalidrawlib") {
            let set = path
                .file_stem()
                .ok_or_else(|| format!("{}: a set has a file name", path.display()))?
                .to_string_lossy()
                .into_owned();
            let file: Value = serde_json::from_str(&fs::read_to_string(&path)?)?;
            sets.insert(set, file);
        }
    }
    let mut gz = GzEncoder::new(Vec::new(), Compression::best());
    gz.write_all(&serde_json::to_vec(&sets)?)?;
    fs::write(
        PathBuf::from(env::var("OUT_DIR")?).join("library.json.gz"),
        gz.finish()?,
    )?;
    Ok(())
}
