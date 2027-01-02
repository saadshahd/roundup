use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub(crate) fn read(path: &Path, max: u64) -> std::io::Result<String> {
    let file = File::open(path)?;
    let from = file.metadata()?.len().saturating_sub(max);
    read_at(file, from, max).map(text)
}

pub(crate) fn read_lines(path: &Path, max: u64) -> std::io::Result<(String, u64)> {
    let file = File::open(path)?;
    let from = file.metadata()?.len().saturating_sub(max);
    let mut lines = read_at(file, from, max)?;
    let whole = lines.iter().rposition(|byte| *byte == b'\n');
    lines.truncate(whole.map_or(0, |last| last + 1));
    let end = from + lines.len() as u64;
    Ok((text(lines), end))
}

pub(crate) fn read_from(path: &Path, from: u64) -> std::io::Result<Option<String>> {
    let file = File::open(path)?;
    if file.metadata()?.len() < from {
        return Ok(None);
    }
    read_at(file, from, u64::MAX).map(|gained| Some(text(gained)))
}

fn read_at(mut file: File, from: u64, max: u64) -> std::io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(from))?;
    let mut read = Vec::new();
    file.take(max).read_to_end(&mut read)?;
    Ok(read)
}

fn text(read: Vec<u8>) -> String {
    String::from_utf8_lossy(&read).into_owned()
}
