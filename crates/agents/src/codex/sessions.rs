use std::ffi::OsString;
use std::io;
use std::path::Path;

const DEPTH: usize = 3;

pub(crate) fn has_session(var: impl Fn(&str) -> Option<OsString>, id: &str) -> io::Result<bool> {
    let home = super::launch::codex_home(&var)
        .filter(|home| home.is_dir())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no Codex home"))?;
    Ok(holds(&home.join("sessions"), id, DEPTH)?
        || holds(&home.join("archived_sessions"), id, DEPTH)?)
}

fn holds(folder: &Path, id: &str, depth: usize) -> io::Result<bool> {
    let entries = match std::fs::read_dir(folder) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(false),
        entries => entries?,
    };
    for entry in entries {
        let entry = entry?;
        if entry.file_name().to_string_lossy().contains(id)
            || depth > 0 && entry.file_type()?.is_dir() && holds(&entry.path(), id, depth - 1)?
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rd11831c_only_a_saved_codex_session_can_be_resumed() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("codex");
        let var = |name: &str| (name == "CODEX_HOME").then(|| home.clone().into_os_string());
        assert!(has_session(var, "id-1").is_err());
        std::fs::create_dir(&home).unwrap();
        assert!(!has_session(var, "id-1").unwrap());
        let day = home.join("sessions/2026/12/26");
        std::fs::create_dir_all(&day).unwrap();
        std::fs::write(day.join("rollout-2026-12-26T10-00-00-id-1.jsonl"), "").unwrap();
        assert!(has_session(var, "id-1").unwrap());
        assert!(!has_session(var, "id-2").unwrap());
    }
}
