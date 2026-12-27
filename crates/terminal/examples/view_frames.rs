use std::path::{Path, PathBuf};
use std::time::Duration;

use terminal::{Output, Terminals};

const CHUNK: usize = 8192;
const QUIET: Duration = Duration::from_millis(1_100);

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [file, cols, rows, dir] = args.as_slice() else {
        return Err("usage: view_frames <byte file> <cols> <rows> <directory>".into());
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir)?;
    let home = tempfile::tempdir()?;
    let terminals = Terminals::open(home.path(), rpc::Bus::new())?;
    let id = terminals.open_read_only("frames", cols.parse()?, rows.parse()?)?;
    let mut view = terminals.subscribe_view(&id, None)?;
    let mut number = 0;
    for chunk in std::fs::read(file)?.chunks(CHUNK) {
        terminals.append(&id, chunk)?;
        while let Ok(frame) = tokio::time::timeout(QUIET, view.next()).await {
            let Some(Output::Bytes { bytes, .. }) = frame else {
                return Err("the view ended".into());
            };
            write(&dir, number, &bytes)?;
            number += 1;
        }
    }
    Ok(())
}

fn write(dir: &Path, number: usize, frame: &[u8]) -> std::io::Result<()> {
    std::fs::write(dir.join(format!("{number:05}.bin")), frame)
}
