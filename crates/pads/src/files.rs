use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

use crate::Error;

pub fn write(dir: &Path, name: &str, text: &str) -> Result<(), Error> {
    let write = || -> io::Result<()> {
        let temp = staged_text(dir, text)?;
        temp.persist(path(dir, name)).map_err(|err| err.error)?;
        Ok(())
    };
    write().map_err(|err| refused(err, name))
}

pub fn write_new(dir: &Path, name: &str, text: &str) -> Result<(), Error> {
    let write = || -> io::Result<()> {
        let temp = staged_text(dir, text)?;
        temp.persist_noclobber(path(dir, name))
            .map_err(|err| err.error)?;
        Ok(())
    };
    write().map_err(|err| refused(err, name))
}

fn staged_text(dir: &Path, text: &str) -> io::Result<NamedTempFile> {
    std::fs::create_dir_all(dir)?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(text.as_bytes())?;
    Ok(temp)
}

pub fn remove(dir: &Path, name: &str) {
    let _ = std::fs::remove_file(path(dir, name));
}

pub fn read(dir: &Path, name: &str) -> Result<Option<String>, Error> {
    match std::fs::read_to_string(path(dir, name)) {
        Ok(text) => Ok(Some(text)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(refused(err, name)),
    }
}

fn path(dir: &Path, name: &str) -> PathBuf {
    dir.join(format!("{name}.md"))
}

fn refused(err: io::Error, name: &str) -> Error {
    let invalid =
        err.kind() == io::ErrorKind::InvalidFilename || err.raw_os_error() == Some(libc::EILSEQ);
    let code = if invalid {
        rpc::code::INVALID_PARAMS
    } else {
        rpc::code::INTERNAL
    };
    Error::new(code, format!("pad file {name}.md: {err}"))
}

pub fn restore(dir: &Path, name: &str, text: &str) -> Result<tempfile::TempPath, Error> {
    write_new(dir, name, text)?;
    tempfile::TempPath::try_from_path(path(dir, name)).map_err(|e| refused(e, name))
}
