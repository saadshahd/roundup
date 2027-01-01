use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::agent::Inbox;
use contracts::message::MessageKind;
use receipts::msg_id;
use serde_json::{Value, json};

use super::Launcher;
use super::conversation::at;

const PEER_PROTOCOL: u64 = 1;

const MODES: [&str; 4] = ["default", "acceptEdits", "plan", "auto"];

pub(super) fn default_mode(config: &Path, cwd: &Path) -> String {
    default_mode_read(&|file| std::fs::read(file), config, cwd)
}

pub(super) fn default_mode_read(
    read: super::launch_files::Read<'_>,
    config: &Path,
    cwd: &Path,
) -> String {
    [
        cwd.join(".claude/settings.local.json"),
        cwd.join(".claude/settings.json"),
        config.join("settings.json"),
    ]
    .iter()
    .find_map(|file| {
        let settings: Value = serde_json::from_slice(&read(file).ok()?).ok()?;
        at(at(&settings, "permissions"), "defaultMode")
            .as_str()
            .map(str::to_owned)
    })
    .filter(|mode| MODES.contains(&mode.as_str()))
    .unwrap_or_else(|| "default".into())
}

const WRITE_BOUND: Duration = Duration::from_secs(2);

const LINE_BYTES: usize = 200;
const CUT: &str = "[cut]";

#[derive(Clone)]
pub struct Entry {
    pub id: u32,
    pub kind: MessageKind,
    pub from: String,
    pub text: String,
    pub one_line: bool,
}

impl Entry {
    pub fn content(&self, from: &str, permission_mode: &str) -> String {
        let text = if self.kind == MessageKind::Question {
            format!(
                "[question #{id} — answer with replyTo: {id}] {}",
                self.text,
                id = self.id
            )
        } else if self.one_line {
            one_line(&self.text)
        } else {
            self.text.clone()
        };
        format!(
            "<cross-session-message from=\"{from}\" from-name=\"{}\" from-mode=\"{permission_mode}\">\n{text}\n</cross-session-message>",
            attribute(&self.from),
        )
    }
}

fn one_line(text: &str) -> String {
    if text.len() <= LINE_BYTES {
        return text.to_owned();
    }
    let mut end = LINE_BYTES - CUT.len();
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{CUT}", &text[..end])
}

fn attribute(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            '"' | '<' | '>' | '\n' | '\r' => '_',
            c => c,
        })
        .collect()
}

pub(super) struct Session {
    pub id: String,
    pub protocol: Option<u64>,
    pub token: String,
}

impl Launcher {
    pub fn socket_path(&self, agent: impl std::fmt::Display) -> std::io::Result<PathBuf> {
        let retained = self
            .retained_inboxes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(&agent.to_string())
            .cloned();
        match retained {
            Some(path) => Ok(path),
            None => Ok(self.socket_dir()?.join(format!("{agent}.sock"))),
        }
    }

    fn peer_origin(&self) -> std::io::Result<String> {
        Ok(format!("uds:{}", self.socket_dir()?.join("rupd").display()))
    }

    pub(crate) fn reattach_inbox(&self, agent: &str, socket: &Path) {
        self.retained_inboxes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(agent.to_owned(), socket.to_owned());
    }

    fn session(&self, socket: &Path) -> Option<Session> {
        if self.is_remote() {
            return self.session_remote(socket);
        }
        let socket = socket.canonicalize().ok()?;
        let sessions = self.conversation_dir.join("sessions");
        let files: Vec<_> = std::fs::read_dir(&sessions).ok()?.flatten().collect();
        let (pid, protocol, id) = files.iter().find_map(|file| {
            let name = file.file_name().into_string().ok()?;
            let pid = name.strip_suffix(".json")?;
            let session: Value = serde_json::from_slice(&std::fs::read(file.path()).ok()?).ok()?;
            let listening = Path::new(at(&session, "messagingSocketPath").as_str()?)
                .canonicalize()
                .ok()?;
            let alive =
                rustix::process::Pid::from_raw(at(&session, "pid").as_i64()?.try_into().ok()?)
                    .is_some_and(|pid| rustix::process::test_kill_process(pid).is_ok());
            let id = at(&session, "sessionId").as_str()?.to_owned();
            (listening == socket && alive)
                .then(|| (pid.to_owned(), at(&session, "peerProtocol").as_u64(), id))
        })?;
        let token = files.iter().find_map(|file| {
            let name = file.file_name().into_string().ok()?;
            name.strip_prefix(&format!("{pid}."))?
                .strip_suffix(".key")?;
            let key: Value = serde_json::from_slice(&std::fs::read(file.path()).ok()?).ok()?;
            at(&key, "peerToken").as_str().map(str::to_owned)
        })?;
        Some(Session {
            id,
            protocol,
            token,
        })
    }

    pub fn inbox_check(&self, agent: &str) -> Inbox {
        let Ok(socket) = self.socket_path(agent) else {
            return Inbox::Missing;
        };
        match self.session(&socket) {
            None => Inbox::Missing,
            Some(session) if session.protocol == Some(PEER_PROTOCOL) => Inbox::Ok,
            Some(_) => Inbox::Mismatch,
        }
    }

    pub fn inbox_session(&self, agent: &str) -> Option<String> {
        self.session(&self.socket_path(agent).ok()?)
            .map(|session| session.id)
    }

    pub fn inbox_previous(&self, agent: &str, path: &Path) -> Result<Option<String>, Inbox> {
        let session = self.inbox_session(agent).ok_or(Inbox::Missing)?;
        let from = self.peer_origin().map_err(|_| Inbox::Missing)?;
        previous(path, &session, &from).map_err(|error| {
            log::warn!("inbox: cannot recover: {error}");
            Inbox::Missing
        })
    }

    pub fn inbox_content(&self, agent: &str, note: &Entry, yolo: bool) -> Result<String, Inbox> {
        let from = self.peer_origin().map_err(|_| Inbox::Missing)?;
        Ok(note.content(&from, &self.inbox_mode(agent, yolo)))
    }

    fn inbox_mode(&self, agent: &str, yolo: bool) -> String {
        if yolo {
            "bypassPermissions".to_owned()
        } else {
            self.modes
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(agent)
                .map(|mode| mode.effective.clone())
                .unwrap_or_else(|| "default".into())
        }
    }

    pub fn inbox_write(
        &self,
        agent: &str,
        notes: &[Entry],
        yolo: bool,
    ) -> Result<Vec<(u32, Vec<u8>)>, Inbox> {
        let permission_mode = self.inbox_mode(agent, yolo);
        let from = self.peer_origin().map_err(|_| Inbox::Missing)?;
        let written = notes
            .iter()
            .map(|note| {
                let content = note.content(&from, &permission_mode);
                line(&json!({
                    "msgV": 1, "msg_id": msg_id(note.id), "type": "user",
                    "message": { "role": "user", "content": content },
                    "priority": "next", "from": from,
                }))
                .map(|line| (note.id, line))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let lines: Vec<u8> = written.iter().flat_map(|(_, line)| line.clone()).collect();
        self.inbox_rewrite(agent, &lines)?;
        Ok(written)
    }

    pub(crate) fn inbox_rewrite(&self, agent: &str, lines: &[u8]) -> Result<(), Inbox> {
        let socket = self.socket_path(agent).map_err(|_| Inbox::Missing)?;
        let token = self.session(&socket).ok_or(Inbox::Missing)?.token;
        let mut body = line(&json!({ "type": "auth", "token": token }))?;
        body.extend_from_slice(lines);
        if self.is_remote() {
            return self.deliver_remote(&socket, &body);
        }
        let mut stream = UnixStream::connect(&socket).map_err(|_| Inbox::Missing)?;
        stream
            .set_write_timeout(Some(WRITE_BOUND))
            .map_err(|_| Inbox::Missing)?;
        stream.write_all(&body).map_err(|_| Inbox::Missing)
    }
}

fn line(value: &Value) -> Result<Vec<u8>, Inbox> {
    let mut line = serde_json::to_vec(value).map_err(|_| Inbox::Missing)?;
    line.push(b'\n');
    Ok(line)
}

pub fn previous(path: &Path, session: &str, sender: &str) -> std::io::Result<Option<String>> {
    #[derive(serde::Deserialize)]
    struct Origin {
        kind: String,
        from: String,
    }
    #[derive(serde::Deserialize)]
    struct Message {
        content: serde_json::Value,
    }
    #[derive(serde::Deserialize)]
    struct Attachment {
        origin: Option<Origin>,
        prompt: Option<String>,
    }
    #[derive(serde::Deserialize)]
    struct Record {
        #[serde(rename = "sessionId")]
        session: Option<String>,
        origin: Option<Origin>,
        message: Option<Message>,
        attachment: Option<Attachment>,
    }
    let file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut reader = BufReader::new(file);
    let mut line = String::new();
    let mut last = None;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || !line.ends_with('\n') {
            break;
        }
        let Ok(record) = serde_json::from_str::<Record>(&line) else {
            continue;
        };
        if record.session.as_deref() != Some(session) {
            continue;
        }
        let (origin, text) = match record.attachment {
            Some(attachment) => (attachment.origin, attachment.prompt),
            None => (
                record.origin,
                record
                    .message
                    .and_then(|message| message.content.as_str().map(str::to_owned)),
            ),
        };
        if let (Some(origin), Some(text)) = (origin, text)
            && origin.kind == "peer"
            && origin.from == sender
        {
            let start = text.find("<cross-session-message ");
            let end = text.rfind("</cross-session-message>");
            last = start.zip(end).and_then(|(start, end)| {
                text.get(start..end + "</cross-session-message>".len())
                    .map(str::to_owned)
            });
        }
    }
    Ok(last)
}

impl Launcher {
    pub(super) fn socket_dir(&self) -> std::io::Result<&Path> {
        if self.sockets.get().is_none() {
            let _ = self.sockets.set(super::launch_files::socket_folder()?);
        }
        self.sockets
            .get()
            .map(tempfile::TempDir::path)
            .ok_or_else(|| std::io::Error::other("messaging socket folder missing"))
    }
}

#[cfg(test)]
#[path = "inbox_tests.rs"]
mod tests;

#[cfg(feature = "test-support")]
impl Launcher {
    pub(crate) fn listen_for_test(
        &self,
        agent: &str,
        read: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) -> std::io::Result<()> {
        use std::io::BufRead;
        let socket = self.socket_path(agent)?;
        std::fs::remove_file(&socket).ok();
        let listener = std::os::unix::net::UnixListener::bind(&socket)?;
        let sessions = self.conversation_dir.join("sessions");
        std::fs::create_dir_all(&sessions)?;
        let session = json!({
            "pid": std::process::id(), "sessionId": agent, "messagingSocketPath": socket,
            "peerProtocol": PEER_PROTOCOL
        });
        std::fs::write(sessions.join(format!("{agent}.json")), session.to_string())?;
        std::fs::write(
            sessions.join(format!("{agent}.test.key")),
            json!({"peerToken": "test"}).to_string(),
        )?;
        std::thread::Builder::new().spawn(move || {
            for stream in listener.incoming().flatten() {
                for line in std::io::BufReader::new(stream)
                    .lines()
                    .map_while(Result::ok)
                {
                    let line: Value = serde_json::from_str(&line).unwrap_or_default();
                    if let Some(text) = at(at(&line, "message"), "content").as_str() {
                        read.lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner)
                            .push(text.to_owned());
                    }
                }
            }
        })?;
        Ok(())
    }
}
