use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

pub(crate) const REPLY_WITHIN: Duration = Duration::from_secs(2);
const SOCKET_PATH_MAX: usize = 103;
const REPLY_MAX: u64 = 4096;
pub(crate) const NO_SESSION: &str = "no session";
pub(crate) const ID_PREFIX: &str = "msg_rup_";

pub(crate) fn message_id(session: &str, message: u32) -> String {
    format!("{}{message}", ids_of(session))
}

pub(super) fn ids_of(session: &str) -> String {
    let session = session.strip_prefix("ses_").unwrap_or(session);
    format!("{ID_PREFIX}{session}_")
}

pub(crate) fn socket_path(temp: &Path, plugin_dir: &Path) -> Option<PathBuf> {
    let digest = Sha256::digest(plugin_dir.as_os_str().as_encoded_bytes());
    let name: String = digest.iter().take(8).map(|b| format!("{b:02x}")).collect();
    let path = temp.join("rup-oc").join(format!("{name}.sock"));
    (path.as_os_str().len() <= SOCKET_PATH_MAX).then_some(path)
}

pub(crate) fn private(socket: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    socket
        .parent()
        .and_then(|folder| std::fs::symlink_metadata(folder).ok())
        .is_some_and(|meta| meta.is_dir() && meta.permissions().mode() & 0o077 == 0)
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Reply {
    Absent,
    Acked,
    Unacked(String),
}

pub(crate) fn hand(
    socket: &Path,
    message: u32,
    text: &str,
    session: Option<&str>,
    within: Duration,
) -> Reply {
    if !private(socket) {
        return Reply::Absent;
    }
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return Reply::Absent;
    };
    let unacked = |why: &str| Reply::Unacked(why.to_owned());
    if stream.set_read_timeout(Some(within)).is_err()
        || stream.set_write_timeout(Some(within)).is_err()
    {
        return unacked("socket timeout unset");
    }
    let mut line = json!({ "id": message, "text": text, "session": session }).to_string();
    line.push('\n');
    if stream.write_all(line.as_bytes()).is_err() {
        return unacked("write failed");
    }
    let mut reply = String::new();
    if BufReader::new((&stream).take(REPLY_MAX))
        .read_line(&mut reply)
        .is_err()
    {
        return unacked("no reply in time");
    }
    read_reply(&reply, message)
}

fn read_reply(line: &str, message: u32) -> Reply {
    let Ok(reply) = serde_json::from_str::<Value>(line) else {
        return Reply::Unacked("unreadable reply".to_owned());
    };
    let acked = reply.get("ok").and_then(Value::as_bool) == Some(true)
        && reply
            .get("id")
            .and_then(Value::as_str)
            .and_then(|id| id.strip_prefix(ID_PREFIX))
            .and_then(|rest| rest.rsplit_once('_'))
            .is_some_and(|(_, tail)| tail == message.to_string());
    if acked {
        return Reply::Acked;
    }
    let why = reply
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("not acknowledged");
    if why == NO_SESSION {
        return Reply::Absent;
    }
    Reply::Unacked(why.chars().take(200).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::net::UnixListener;

    fn serve(reply: &'static str) -> (tempfile::TempDir, PathBuf, std::thread::JoinHandle<String>) {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        let path = dir.path().join("s.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let handle = crate::lane::thread("test", move || {
            let (stream, _) = listener.accept().unwrap();
            let mut request = String::new();
            BufReader::new(&stream).read_line(&mut request).unwrap();
            if !reply.is_empty() {
                (&stream).write_all(reply.as_bytes()).unwrap();
            }
            std::thread::sleep(Duration::from_millis(300));
            request
        })
        .unwrap();
        (dir, path, handle)
    }

    #[test]
    fn op2_only_an_ok_with_the_messages_own_id_acknowledges_it() {
        let (_dir, path, handle) = serve("{\"ok\":true,\"id\":\"msg_rup_abc_12\"}\n");
        let reply = hand(&path, 12, "hi", Some("ses_abc"), REPLY_WITHIN);
        assert_eq!(reply, Reply::Acked);
        let request: Value = serde_json::from_str(&handle.join().unwrap()).unwrap();
        assert_eq!(
            request,
            json!({"id": 12, "text": "hi", "session": "ses_abc"})
        );

        for (line, why) in [
            (
                "{\"ok\":true,\"id\":\"msg_rup_abc_13\"}",
                "not acknowledged",
            ),
            ("{\"ok\":true,\"id\":\"msg_abc_12\"}", "not acknowledged"),
            ("{\"ok\":true}", "not acknowledged"),
            ("{\"ok\":false,\"error\":\"boom\"}", "boom"),
            ("not json", "unreadable reply"),
        ] {
            assert_eq!(
                read_reply(line, 12),
                Reply::Unacked(why.to_owned()),
                "{line}"
            );
        }
    }

    #[test]
    fn op3_a_plugin_without_a_conversation_has_not_taken_the_message() {
        assert_eq!(
            read_reply("{\"ok\":false,\"error\":\"no session\"}", 12),
            Reply::Absent
        );
    }

    #[test]
    fn op5_no_listener_is_absent_and_a_silent_plugin_is_unacked_in_time() {
        let dir = tempfile::tempdir().unwrap();
        let reply = hand(&dir.path().join("none.sock"), 1, "hi", None, REPLY_WITHIN);
        assert_eq!(reply, Reply::Absent);

        let (_dir, path, _handle) = serve("");
        let started = std::time::Instant::now();
        let reply = hand(&path, 1, "hi", None, Duration::from_millis(100));
        assert!(matches!(reply, Reply::Unacked(_)), "{reply:?}");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn op1_a_symlinked_or_shared_socket_folder_is_never_used() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path, _handle) = serve("{\"ok\":true,\"id\":\"msg_rup_abc_12\"}\n");
        let outside = tempfile::tempdir().unwrap();
        let link = outside.path().join("rup-oc");
        std::os::unix::fs::symlink(dir.path(), &link).unwrap();
        assert_eq!(
            hand(&link.join("s.sock"), 12, "hi", None, REPLY_WITHIN),
            Reply::Absent
        );
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(hand(&path, 12, "hi", None, REPLY_WITHIN), Reply::Absent);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(hand(&path, 12, "hi", None, REPLY_WITHIN), Reply::Acked);
    }

    #[test]
    fn op1_the_socket_name_is_stable_per_plugin_folder_and_refused_when_too_long() {
        let temp = Path::new("/var/folders/x/T");
        let a = socket_path(temp, Path::new("/data/agents/7.opencode")).unwrap();
        assert_eq!(
            a,
            socket_path(temp, Path::new("/data/agents/7.opencode")).unwrap()
        );
        assert_ne!(
            a,
            socket_path(temp, Path::new("/data/agents/8.opencode")).unwrap()
        );
        assert!(a.starts_with("/var/folders/x/T/rup-oc"));
        let deep = PathBuf::from(format!("/{}", "d".repeat(90)));
        assert_eq!(
            socket_path(&deep, Path::new("/data/agents/7.opencode")),
            None
        );
    }
}
