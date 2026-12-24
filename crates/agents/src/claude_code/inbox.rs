use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::agent::Inbox;
use contracts::message::MessageKind;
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

const MSG_ID_PREFIX: &str = "00000000-0000-4000-8000-";

fn msg_id(id: u32) -> String {
    format!("{MSG_ID_PREFIX}{id:012x}")
}

fn message_of(msg_id: &str) -> Option<u32> {
    u32::from_str_radix(msg_id.strip_prefix(MSG_ID_PREFIX)?, 16).ok()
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

    pub fn inbox_write(&self, agent: &str, notes: &[Entry], yolo: bool) -> Result<(), Inbox> {
        let permission_mode = self.inbox_mode(agent, yolo);
        let socket = self.socket_path(agent).map_err(|_| Inbox::Missing)?;
        let token = self.session(&socket).ok_or(Inbox::Missing)?.token;
        let from = self.peer_origin().map_err(|_| Inbox::Missing)?;
        let mut lines = vec![json!({ "type": "auth", "token": token })];
        for note in notes {
            let content = note.content(&from, &permission_mode);
            lines.push(json!({
                "msgV": 1, "msg_id": msg_id(note.id), "type": "user",
                "message": { "role": "user", "content": content },
                "priority": "next", "from": from,
            }));
        }
        let mut body = Vec::new();
        for line in &lines {
            serde_json::to_writer(&mut body, line).map_err(|_| Inbox::Missing)?;
            body.push(b'\n');
        }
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

pub fn enqueued(path: &Path, text: &str) -> bool {
    let line = text.lines().next().unwrap_or_default();
    let mut end = line.len().min(LINE_BYTES);
    while !line.is_char_boundary(end) {
        end -= 1;
    }
    let needle = &line[..end];
    let Ok(file) = std::fs::File::open(path) else {
        return false;
    };
    BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .any(|line| {
            line.contains("\"enqueue\"")
                && serde_json::from_str::<Value>(&line).is_ok_and(|record| {
                    at(&record, "type") == "queue-operation"
                        && at(&record, "operation") == "enqueue"
                        && at(&record, "content")
                            .as_str()
                            .is_some_and(|content| content.contains(needle))
                })
        })
}

pub fn recorded(path: &Path, from: u64) -> (Vec<u32>, u64) {
    let Ok(file) = std::fs::File::open(path) else {
        return (Vec::new(), from);
    };
    recorded_from(file, from)
}

fn recorded_from(mut file: impl Read + Seek, from: u64) -> (Vec<u32>, u64) {
    let read = || -> std::io::Result<_> {
        let end = file.seek(SeekFrom::End(0))?;
        let start = from.min(end);
        file.seek(SeekFrom::Start(start))?;
        let line = ReceiptLine {
            reader: std::cell::RefCell::new(BufReader::new(file.take(end - start))),
            complete: std::cell::Cell::new(false),
            bytes: std::cell::Cell::new(0),
            valid: std::cell::Cell::new(true),
            pending: std::cell::RefCell::new(([0; 256], 0, 0)),
        };
        let mut de = serde_json::Deserializer::from_reader(&line);
        let mut ids = Vec::new();
        let mut cursor = start;
        loop {
            use serde::de::DeserializeSeed;
            let result = ReceiptFields::Record.deserialize(&mut de).and_then(|id| {
                de.end()?;
                Ok(id)
            });
            if let Err(error) = &result
                && error.is_io()
            {
                return Err(std::io::Error::other(error.to_string()));
            }
            std::io::copy(&mut &line, &mut std::io::sink())?;
            if !line.complete.get() {
                break;
            }
            cursor = start + line.bytes.get();
            if line.valid.get()
                && let Ok((_, Some(id))) = &result
            {
                ids.push(*id);
            }
            if result.is_err() {
                de = serde_json::Deserializer::from_reader(&line);
            }
            line.complete.set(false);
            line.valid.set(true);
        }
        Ok((ids, cursor))
    };
    read().unwrap_or_else(|_| (Vec::new(), from))
}

enum ReceiptFields {
    Record,
    Attachment,
    Origin,
    Text,
}
impl<'de> serde::de::DeserializeSeed<'de> for ReceiptFields {
    type Value = (bool, Option<u32>);
    fn deserialize<D: serde::Deserializer<'de>>(self, de: D) -> Result<Self::Value, D::Error> {
        de.deserialize_any(self)
    }
}
impl<'de> serde::de::Visitor<'de> for ReceiptFields {
    type Value = (bool, Option<u32>);
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("receipt fields")
    }
    fn visit_map<A: serde::de::MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        use serde::Deserialize;
        #[derive(Deserialize)]
        #[serde(field_identifier)]
        enum Field {
            #[serde(rename = "origin")]
            Origin,
            #[serde(rename = "attachment")]
            Attachment,
            #[serde(rename = "kind")]
            Kind,
            #[serde(rename = "msg_id")]
            MsgId,
            #[serde(other)]
            Other,
        }
        let mut origin = (false, None);
        let mut attachment = None;
        let mut kind = false;
        let mut id = None;
        while let Some(field) = map.next_key::<Field>()? {
            match (&self, field) {
                (Self::Record | Self::Attachment, Field::Origin) => {
                    origin = map.next_value_seed(ReceiptFields::Origin)?
                }
                (Self::Record, Field::Attachment) => {
                    attachment = map.next_value_seed(ReceiptFields::Attachment)?.1
                }
                (Self::Origin, Field::Kind) => kind = map.next_value_seed(ReceiptFields::Text)?.0,
                (Self::Origin, Field::MsgId) => id = map.next_value_seed(ReceiptFields::Text)?.1,
                _ => {
                    map.next_value::<Skipped>()?;
                }
            }
        }
        Ok((
            !matches!(self, Self::Text),
            if matches!(self, Self::Origin) {
                kind.then_some(id).flatten()
            } else if origin.0 {
                origin.1
            } else {
                attachment
            },
        ))
    }
    fn visit_seq<A: serde::de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
        while seq.next_element::<Skipped>()?.is_some() {}
        Ok((false, None))
    }
    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok((false, None))
    }
    fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
        Ok(if matches!(self, Self::Text) {
            (value == "peer", message_of(value))
        } else {
            (false, None)
        })
    }
}

struct ReceiptLine<R> {
    reader: std::cell::RefCell<R>,
    complete: std::cell::Cell<bool>,
    bytes: std::cell::Cell<u64>,
    valid: std::cell::Cell<bool>,
    pending: std::cell::RefCell<([u8; 256], usize, usize)>,
}

fn scratch_error() -> std::io::Error {
    std::io::Error::other("receipt scratch range out of bounds")
}

fn store(out: &mut [u8], at: usize, bytes: &[u8]) -> std::io::Result<()> {
    out.get_mut(at..at + bytes.len())
        .ok_or_else(scratch_error)?
        .copy_from_slice(bytes);
    Ok(())
}

impl<R: BufRead> ReceiptLine<R> {
    fn byte(&self) -> std::io::Result<Option<u8>> {
        let mut reader = self.reader.borrow_mut();
        let next = reader.fill_buf()?.first().copied();
        if next.is_some() {
            reader.consume(1);
            self.bytes.set(self.bytes.get() + 1);
        }
        if next == Some(b'\n') {
            self.complete.set(true);
            return Ok(None);
        }
        Ok(next)
    }

    fn string(&self, out: &mut [u8]) -> std::io::Result<usize> {
        let mut length = 1;
        store(out, 0, b"\"")?;
        let mut overflow = false;
        let mut high_surrogate = false;
        loop {
            let mut reader = self.reader.borrow_mut();
            let buffer = reader.fill_buf()?;
            let run = buffer
                .iter()
                .position(|b| !matches!(b, 0x20..=0x21 | 0x23..=0x5b | 0x5d..=0x7f))
                .unwrap_or(buffer.len());
            if run > 0 {
                if high_surrogate {
                    self.valid.set(false);
                }
                if !overflow && length + run < out.len() {
                    let chunk = buffer.get(..run).ok_or_else(scratch_error)?;
                    store(out, length, chunk)?;
                    length += run;
                } else {
                    overflow = true;
                }
                reader.consume(run);
                self.bytes.set(self.bytes.get() + run as u64);
                continue;
            }
            drop(reader);
            let Some(byte) = self.byte()? else {
                return Ok(0);
            };
            let mut unit = [0; 12];
            unit[0] = byte;
            let mut count = 1;
            match byte {
                b'"' => {
                    if high_surrogate {
                        self.valid.set(false);
                    }
                    if overflow {
                        store(out, 0, b"\"~\"")?;
                        return Ok(3);
                    }
                    store(out, length, b"\"")?;
                    return Ok(length + 1);
                }
                b'\\' => {
                    let Some(escape) = self.byte()? else {
                        return Ok(0);
                    };
                    unit[1] = escape;
                    count = 2;
                    if escape == b'u' {
                        let mut value = 0u16;
                        for slot in unit.iter_mut().skip(2).take(4) {
                            let Some(hex) = self.byte()? else {
                                return Ok(0);
                            };
                            *slot = hex;
                            if let Some(digit) = (hex as char).to_digit(16) {
                                value = (value << 4) | digit as u16;
                            } else {
                                self.valid.set(false);
                            }
                        }
                        count = 6;
                        if high_surrogate {
                            if !(0xdc00..=0xdfff).contains(&value) {
                                self.valid.set(false);
                            }
                            high_surrogate = false;
                        } else if (0xd800..=0xdbff).contains(&value) {
                            high_surrogate = true;
                        } else if (0xdc00..=0xdfff).contains(&value) {
                            self.valid.set(false);
                        }
                    } else {
                        if high_surrogate
                            || !matches!(
                                escape,
                                b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't'
                            )
                        {
                            self.valid.set(false);
                        }
                        high_surrogate = false;
                    }
                }
                0x80..=0xff => {
                    if high_surrogate {
                        self.valid.set(false);
                    }
                    count = match byte {
                        0xc2..=0xdf => 2,
                        0xe0..=0xef => 3,
                        0xf0..=0xf4 => 4,
                        _ => 1,
                    };
                    for slot in unit.iter_mut().skip(1).take(count - 1) {
                        let Some(next) = self.byte()? else {
                            return Ok(0);
                        };
                        *slot = next;
                    }
                    if unit
                        .get(..count)
                        .is_none_or(|bytes| std::str::from_utf8(bytes).is_err())
                    {
                        self.valid.set(false);
                    }
                }
                _ => {
                    self.valid.set(false);
                }
            }
            if !overflow && length + count < out.len() {
                let piece = unit.get(..count).ok_or_else(scratch_error)?;
                store(out, length, piece)?;
                length += count;
            } else {
                overflow = true;
            }
        }
    }
}

impl<R: BufRead> Read for &ReceiptLine<R> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let mut pending = self.pending.borrow_mut();
        let (buffer, offset, length) = &mut *pending;
        if *offset == *length {
            if self.complete.get() {
                return Ok(0);
            }
            let Some(byte) = self.byte()? else {
                return Ok(0);
            };
            *offset = 0;
            *length = if byte == b'"' {
                let length = self.string(buffer)?;
                if length == 0 {
                    self.valid.set(false);
                }
                length
            } else {
                buffer[0] = byte;
                1
            };
        }
        let count = out.len().min(*length - *offset);
        let (Some(to), Some(from)) = (out.get_mut(..count), buffer.get(*offset..*offset + count))
        else {
            return Err(scratch_error());
        };
        to.copy_from_slice(from);
        *offset += count;
        Ok(count)
    }
}

struct Skipped;
impl<'de> serde::Deserialize<'de> for Skipped {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = Skipped;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("JSON value")
            }
            fn visit_bool<E>(self, _: bool) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_i64<E>(self, _: i64) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_u64<E>(self, _: u64) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_f64<E>(self, _: f64) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_str<E>(self, _: &str) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_unit<E>(self) -> Result<Skipped, E> {
                Ok(Skipped)
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Skipped, A::Error> {
                while seq.next_element::<Skipped>()?.is_some() {}
                Ok(Skipped)
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(
                self,
                mut map: A,
            ) -> Result<Skipped, A::Error> {
                while map.next_key::<Skipped>()?.is_some() {
                    map.next_value::<Skipped>()?;
                }
                Ok(Skipped)
            }
        }
        de.deserialize_any(Visitor)
    }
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
