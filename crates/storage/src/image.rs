use std::path::Path;

use rusqlite::Connection;

use crate::added;

const PACKED: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/fresh.packed"));
const FILE_VERSIONS_AT: usize = 18;
const ROLLBACK_JOURNAL: [u8; 2] = [1, 1];

fn unpacked() -> std::io::Result<Vec<u8>> {
    let mut image = vec![0; added::LEN];
    let mut rest = PACKED;
    for &(from, to) in added::KEPT {
        let (part, after) = rest
            .split_at_checked(to - from)
            .ok_or_else(|| std::io::Error::other("the packed image is short"))?;
        overwrite(&mut image, from, part)?;
        rest = after;
    }
    Ok(image)
}

fn overwrite(image: &mut [u8], at: usize, bytes: &[u8]) -> std::io::Result<()> {
    image
        .get_mut(at..at + bytes.len())
        .ok_or_else(|| std::io::Error::other("a place in the image is out of range"))?
        .copy_from_slice(bytes);
    Ok(())
}

fn reidentified() -> std::io::Result<Vec<u8>> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random).map_err(|e| std::io::Error::other(e.to_string()))?;
    let id = format!("{:032x}", u128::from_be_bytes(random));
    let mut image = unpacked()?;
    for &at in added::IDS {
        overwrite(&mut image, at, id.as_bytes())?;
    }
    Ok(image)
}

pub(crate) fn seed_fresh(path: &Path) -> std::io::Result<bool> {
    if path.exists() {
        return Ok(false);
    }
    let staging = path.with_extension("db.new");
    for leftover in ["db.new-wal", "db.new-shm"] {
        let _ = std::fs::remove_file(path.with_extension(leftover));
    }
    std::fs::write(&staging, reidentified()?)?;
    rustix::fs::fsync(std::fs::File::open(&staging)?)?;
    let linked = std::fs::hard_link(&staging, path);
    std::fs::remove_file(&staging)?;
    match linked {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(false),
        Err(e) => Err(e),
    }
}

pub fn memory() -> rusqlite::Result<Connection> {
    image(false)
}

pub(crate) fn reference() -> rusqlite::Result<Connection> {
    image(true)
}

fn image(read_only: bool) -> rusqlite::Result<Connection> {
    let mut db = Connection::open_in_memory()?;
    let image = unpacked()
        .and_then(|mut image| {
            overwrite(&mut image, FILE_VERSIONS_AT, &ROLLBACK_JOURNAL).map(|()| image)
        })
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))?;
    db.deserialize_read_exact(rusqlite::MAIN_DB, &image[..], image.len(), read_only)?;
    Ok(db)
}
