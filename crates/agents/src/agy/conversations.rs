use std::ffi::OsString;
use std::io;
use std::path::PathBuf;

const CONVERSATIONS: &str = ".gemini/antigravity-cli/brain";
const TRANSCRIPT: &str = ".system_generated/logs/transcript_full.jsonl";

pub(crate) fn has_conversation(
    var: impl Fn(&str) -> Option<OsString>,
    id: &str,
) -> io::Result<bool> {
    let home = var("HOME").ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home"))?;
    let all = PathBuf::from(home).join(CONVERSATIONS);
    match std::fs::read_dir(&all) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        read => read.and_then(|_| all.join(id).try_exists()),
    }
}

pub(crate) fn transcript(var: impl Fn(&str) -> Option<OsString>, id: &str) -> Option<PathBuf> {
    let all = PathBuf::from(var("HOME")?).join(CONVERSATIONS);
    Some(all.join(id).join(TRANSCRIPT))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rd11831d_only_a_conversation_that_agy_holds_can_be_resumed() {
        let home = tempfile::tempdir().unwrap();
        let var = |name: &str| (name == "HOME").then(|| home.path().as_os_str().to_owned());
        assert!(!has_conversation(var, "id-1").unwrap());
        let all = home.path().join(CONVERSATIONS);
        std::fs::create_dir_all(all.parent().unwrap()).unwrap();
        std::fs::write(&all, "").unwrap();
        assert!(has_conversation(var, "id-1").is_err());
        std::fs::remove_file(&all).unwrap();
        std::fs::create_dir_all(all.join("id-1")).unwrap();
        assert!(has_conversation(var, "id-1").unwrap());
        assert!(!has_conversation(var, "id-2").unwrap());
    }

    #[test]
    fn tg20_the_transcript_is_the_file_that_agys_hooks_name() {
        let recorded: serde_json::Value =
            serde_json::from_str(include_str!("recorded/post_invocation.json")).unwrap();
        let var = |name: &str| (name == "HOME").then(|| "/home/me".into());
        let id = recorded["conversationId"].as_str().unwrap();
        assert_eq!(
            transcript(var, id).unwrap().to_str(),
            recorded["transcriptPath"].as_str()
        );
    }
}
