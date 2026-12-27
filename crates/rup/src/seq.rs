use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};

pub(crate) use rpc::spool::root;

pub fn next(agent: &str) -> io::Result<String> {
    next_in(&root()?, agent)
}

fn next_in(root: &std::path::Path, agent: &str) -> io::Result<String> {
    if agent.is_empty() || agent.contains(['/', ':', '\0']) || agent.starts_with('.') {
        return Err(io::Error::other("the agent id cannot name a sequence file"));
    }
    let dir = root.join("seq");
    fs::create_dir_all(&dir)?;
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(format!(".{agent}.lock")))?;
    rpc::spool::lock_within(&lock)?;
    let path = dir.join(agent);
    let seq = last(&path)? + 1;
    let temp = dir.join(format!(".{agent}"));
    let mut file = File::create(&temp)?;
    file.write_all(seq.to_string().as_bytes())?;
    file.sync_data()?;
    fs::rename(&temp, &path)?;
    File::open(&dir)?.sync_all()?;
    Ok(format!("{agent}:{seq}"))
}

fn last(path: &std::path::Path) -> io::Result<u64> {
    let text = match fs::read_to_string(path) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(0),
        read => read?,
    };
    match text.trim() {
        "" => Ok(0),
        n => n
            .parse()
            .map_err(|_| io::Error::other("the sequence file is not a number")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mc21_seq_never_repeats_across_a_rup_restart() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(next_in(dir.path(), "a1").unwrap(), "a1:1");
        assert_eq!(next_in(dir.path(), "a1").unwrap(), "a1:2");
        assert_eq!(next_in(dir.path(), "b2").unwrap(), "b2:1");
        assert!(next_in(dir.path(), "../x").is_err());
    }

    #[test]
    fn a8473p_a_failed_write_keeps_the_sequence() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(next_in(dir.path(), "a1").unwrap(), "a1:1");
        let blocked = dir.path().join("seq/.a1");
        fs::create_dir(&blocked).unwrap();
        assert!(next_in(dir.path(), "a1").is_err());
        fs::remove_dir(&blocked).unwrap();
        assert_eq!(next_in(dir.path(), "a1").unwrap(), "a1:2");
    }
}
