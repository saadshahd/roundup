use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

const CONVERSATIONS: &str = ".gemini/antigravity-cli/brain";

pub(crate) fn has_conversation(
    var: impl Fn(&str) -> Option<OsString>,
    id: &str,
) -> io::Result<bool> {
    let home = var("HOME").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home"))?;
    let all = PathBuf::from(home).join(CONVERSATIONS);
    std::fs::read_dir(&all)?;
    all.join(id).try_exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rd11831d_only_a_conversation_that_agy_holds_can_be_resumed() {
        let home = tempfile::tempdir().unwrap();
        let var = |name: &str| (name == "HOME").then(|| home.path().as_os_str().to_owned());
        assert!(has_conversation(var, "id-1").is_err());
        std::fs::create_dir_all(home.path().join(CONVERSATIONS).join("id-1")).unwrap();
        assert!(has_conversation(var, "id-1").unwrap());
        assert!(!has_conversation(var, "id-2").unwrap());
    }
}
