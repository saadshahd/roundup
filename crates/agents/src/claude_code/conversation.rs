//! A35: vendor storage stays here. A Mark freezes complete JSONL records, not a mutable file offset.

use std::io::Write;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use contracts::agent::{ContextPart, ContextPartKind, ConversationCard};
use regex::Regex;
use rpc::RpcError;
use serde_json::Value;
use std::sync::LazyLock;

use super::discovery::io_error;
use super::vendor_list::Sidecar;
use super::{Launcher, is_uuid};

// Faults stay thread-local so filesystem observers cannot affect another import.
#[cfg(test)]
thread_local! {
    static IO_FAILURE: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

fn io<T, E: std::fmt::Display>(
    path: &Path,
    operation: &str,
    call: impl FnOnce() -> Result<T, E>,
) -> Result<T, RpcError> {
    #[cfg(not(test))]
    let _ = operation;
    #[cfg(test)]
    if IO_FAILURE.with(|fault| fault.get().is_some_and(|name| name == operation)) {
        return Err(io_error(
            path,
            std::io::Error::other(format!("injected {operation} failure")),
        ));
    }
    call().map_err(|err| io_error(path, err))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct RetainedCopy {
    path: PathBuf,
    owner: PathBuf,
    text: String,
}

impl RetainedCopy {
    fn read(ownership: &[u8]) -> Result<Self, RpcError> {
        serde_json::from_slice(ownership).map_err(RpcError::internal)
    }

    fn metadata(path: &Path) -> Result<Option<std::fs::Metadata>, RpcError> {
        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_file() => Ok(Some(metadata)),
            Ok(_) => Err(RpcError::conflict(
                "retained conversation ownership changed; preserving it",
            )),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(io_error(path, err)),
        }
    }

    fn same_file(a: &std::fs::Metadata, b: &std::fs::Metadata) -> bool {
        a.dev() == b.dev() && a.ino() == b.ino()
    }

    fn sync(&self) -> Result<(), RpcError> {
        let mut dir = self.path.parent();
        // Persist the transcript entry and the newly made vendor project/config directories.
        for _ in 0..4 {
            let Some(path) = dir else {
                break;
            };
            io(path, "sync directory", || {
                std::fs::File::open(path).and_then(|dir| dir.sync_all())
            })?;
            dir = path.parent();
        }
        Ok(())
    }
}

impl Launcher {
    pub(crate) fn conversation_path(&self, cwd: &Path, id: &str) -> Result<PathBuf, RpcError> {
        if !is_uuid(id) {
            return Err(RpcError::internal("invalid saved conversation id"));
        }
        let _ = cwd;
        self.storage_path(serde_json::json!({"op":"resolve", "sessionId":id}))
    }

    fn storage_path(&self, request: Value) -> Result<PathBuf, RpcError> {
        self.sidecar()?.path(&self.conversation_dir, request)
    }

    fn sidecar(&self) -> Result<&Sidecar, RpcError> {
        self.sidecar.as_ref().ok_or_else(|| RpcError::not_found(
            "roundup's bundled Node runtime was not found; reinstall roundup (or set ROUNDUP_SIDECAR_DIR)"
        ))
    }

    /// U8825b: whether Claude Code saved a transcript for conversation `id`. It writes none for
    /// a session that ended before its first prompt. Without the bundled runtime nothing can say,
    /// so the conversation stands as saved and a resume goes on as it always has.
    pub async fn has_transcript(&self, id: &str) -> Result<bool, RpcError> {
        if !is_uuid(id) {
            return Err(RpcError::internal("invalid saved conversation id"));
        }
        let saved = match self.sidecar() {
            Ok(sidecar) => sidecar.saved(&self.conversation_dir, id).await,
            Err(error) => Err(error),
        };
        match saved {
            Err(error) if error.code == rpc::code::NOT_FOUND => Ok(true),
            saved => saved,
        }
    }

    /// HU20a: put a saved conversation where the Adapter looks for it, as session `id` of `cwd`.
    pub fn place_conversation(
        &self,
        cwd: &Path,
        id: &str,
        bytes: &[u8],
    ) -> Result<PathBuf, RpcError> {
        self.place(cwd, id, bytes, None)
    }

    pub fn place_moved_conversation(
        &self,
        cwd: &Path,
        id: &str,
        bytes: &[u8],
        source: &Path,
    ) -> Result<PathBuf, RpcError> {
        self.place(cwd, id, bytes, Some(source))
    }

    fn place(
        &self,
        cwd: &Path,
        id: &str,
        bytes: &[u8],
        source: Option<&Path>,
    ) -> Result<PathBuf, RpcError> {
        let path = self.storage_path(serde_json::json!(
            {"op":"destination", "sessionId":id, "dir":cwd, "prepare":true, "source":source}
        ))?;
        std::fs::write(&path, bytes).map_err(|error| io_error(&path, error))?;
        Ok(path)
    }

    pub fn transcript_under(&self, home: &Path, cwd: &Path, id: &str) -> Result<PathBuf, RpcError> {
        if !is_uuid(id) {
            return Err(RpcError::internal("invalid saved conversation id"));
        }
        let bucket = self.storage_path(serde_json::json!({"op":"bucket", "dir":cwd}))?;
        Ok(home
            .join(".claude")
            .join("projects")
            .join(bucket)
            .join(format!("{id}.jsonl")))
    }

    pub async fn release_copy(&self, cwd: &Path, id: &str) -> Result<bool, RpcError> {
        if !is_uuid(id) {
            return Err(RpcError::internal("invalid saved conversation id"));
        }
        self.sidecar()?
            .release(&self.conversation_dir, id, cwd)
            .await
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn save_for_test(&self, cwd: &Path, id: &str, bytes: &[u8]) -> Result<PathBuf, RpcError> {
        self.place_conversation(cwd, id, bytes)
    }

    #[cfg(test)]
    pub(crate) fn replace_retained_for_test(
        &self,
        cwd: &Path,
        id: &str,
        bytes: &[u8],
    ) -> Result<(), RpcError> {
        std::fs::write(self.conversation_path(cwd, id)?, bytes).map_err(RpcError::internal)
    }

    #[cfg(test)]
    pub(crate) fn assert_retained_for_test(&self, cwd: &Path, id: &str, expected: &[u8]) {
        assert_eq!(
            std::fs::read(self.conversation_path(cwd, id).unwrap()).unwrap(),
            expected
        );
    }

    #[cfg(test)]
    pub(crate) fn retained_copy_exists_for_test(&self, ownership: &[u8]) -> bool {
        RetainedCopy::read(ownership)
            .unwrap()
            .path
            .try_exists()
            .unwrap()
    }

    #[cfg(test)]
    pub(crate) fn interrupt_copy_for_test(&self, ownership: &[u8]) {
        let copy = RetainedCopy::read(ownership).unwrap();
        std::fs::remove_file(copy.path).unwrap();
        std::fs::write(copy.owner, b"{").unwrap();
    }

    #[cfg(test)]
    pub(crate) fn copy_owner_exists_for_test(&self, ownership: &[u8]) -> bool {
        RetainedCopy::read(ownership)
            .unwrap()
            .owner
            .try_exists()
            .unwrap()
    }

    /// A saved id whose file is missing is an error, never an empty conversation.
    pub fn record_conversation(&self, cwd: &Path, id: &str) -> Result<Vec<u8>, RpcError> {
        let path = self.conversation_path(cwd, id)?;
        let mut bytes = std::fs::read(&path).map_err(|err| io_error(&path, err))?;
        // Claude appends records. A concurrent incomplete last record belongs to a later Mark.
        let end = bytes
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |end| end + 1);
        if end == 0 {
            return Err(RpcError::internal(
                "saved conversation has no complete records",
            ));
        }
        bytes.truncate(end);
        for line in bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty()) {
            let record: Value = serde_json::from_slice(line).map_err(RpcError::internal)?;
            if !record.is_object() {
                return Err(RpcError::internal("conversation record is not an object"));
            }
        }
        Ok(bytes)
    }

    /// Create a new conversation from the frozen end, without opening the original for writing.
    /// Returns the id A22's launcher can resume; nothing starts or changes the Rail here.
    pub fn copy_conversation(&self, cwd: &Path, mark: &[u8]) -> Result<String, RpcError> {
        let (id, ownership) = self.prepare_conversation(cwd, mark)?;
        let copy = RetainedCopy::read(&ownership)?;
        let dir = copy
            .path
            .parent()
            .ok_or_else(|| RpcError::internal("missing conversation directory"))?;
        io(dir, "create directory", || std::fs::create_dir_all(dir))?;
        let mut file = io(dir, "create temporary file", || {
            tempfile::NamedTempFile::new_in(dir)
        })?;
        let scratch = file.path().to_path_buf();
        io(&scratch, "write temporary file", || {
            file.write_all(copy.text.as_bytes())
        })?;
        io(&scratch, "sync temporary file", || {
            file.as_file().sync_all()
        })?;
        io(&copy.path, "persist temporary file", || {
            file.persist_noclobber(&copy.path)
        })
        .map_err(|err| io_error(&scratch, err))?;
        copy.sync()?;
        Ok(id)
    }

    /// Reserve an opaque ownership record before creating a retained vendor file. The Rail
    /// stores these bytes without interpreting vendor paths or records (P4).
    pub(crate) fn prepare_conversation(
        &self,
        cwd: &Path,
        mark: &[u8],
    ) -> Result<(String, Vec<u8>), RpcError> {
        let mut random = [0u8; 16];
        getrandom::fill(&mut random).map_err(RpcError::internal)?;
        random[6] = (random[6] & 0x0f) | 0x40;
        random[8] = (random[8] & 0x3f) | 0x80;
        let [
            b0,
            b1,
            b2,
            b3,
            b4,
            b5,
            b6,
            b7,
            b8,
            b9,
            b10,
            b11,
            b12,
            b13,
            b14,
            b15,
        ] = random;
        let id = format!(
            "{b0:02x}{b1:02x}{b2:02x}{b3:02x}-{b4:02x}{b5:02x}-{b6:02x}{b7:02x}-{b8:02x}{b9:02x}-{b10:02x}{b11:02x}{b12:02x}{b13:02x}{b14:02x}{b15:02x}"
        );
        let path = self.storage_path(
            serde_json::json!({"op":"destination", "sessionId":id, "dir":cwd, "prepare":true}),
        )?;
        if path.try_exists().map_err(|err| io_error(&path, err))? {
            return Err(RpcError::conflict(
                "retained conversation destination exists",
            ));
        }
        let end = mark
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |at| at + 1);
        let complete = mark.get(..end).filter(|complete| !complete.is_empty());
        let Some(complete) = complete else {
            return Err(RpcError::internal("conversation has no complete records"));
        };
        let mut bytes = Vec::new();
        for line in complete
            .split(|b| *b == b'\n')
            .filter(|line| !line.is_empty())
        {
            let mut record: Value = serde_json::from_slice(line).map_err(RpcError::internal)?;
            let fields = record
                .as_object_mut()
                .ok_or_else(|| RpcError::internal("conversation record is not an object"))?;
            if fields.contains_key("sessionId") {
                fields.insert("sessionId".into(), Value::String(id.clone()));
            }
            serde_json::to_writer(&mut bytes, &record).map_err(RpcError::internal)?;
            bytes.push(b'\n');
        }
        let owner = path.with_extension("roundup-owned");
        if owner.try_exists().map_err(|err| io_error(&owner, err))? {
            return Err(RpcError::conflict(
                "retained conversation ownership destination exists",
            ));
        }
        let copy = RetainedCopy {
            path,
            owner,
            text: String::from_utf8(bytes).map_err(RpcError::internal)?,
        };
        let ownership = serde_json::to_vec(&copy).map_err(RpcError::internal)?;
        Ok((id, ownership))
    }

    pub(crate) fn write_conversation(&self, ownership: &[u8]) -> Result<(), RpcError> {
        let copy = RetainedCopy::read(ownership)?;
        let dir = copy
            .path
            .parent()
            .ok_or_else(|| RpcError::internal("missing conversation directory"))?;
        io(dir, "create directory", || std::fs::create_dir_all(dir))?;
        // The recorded scratch identity owns any interrupted write. Only a complete, synced
        // file gets a transcript name; retain its hard link until the Rail publication commits.
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&copy.owner)
            .map_err(|err| io_error(&copy.owner, err))?;
        io(&copy.owner, "write ownership", || {
            file.write_all(copy.text.as_bytes())
        })?;
        io(&copy.owner, "sync ownership", || file.sync_all())?;
        io(&copy.path, "link ownership", || {
            std::fs::hard_link(&copy.owner, &copy.path)
        })
        .map_err(|err| io_error(&copy.owner, err))?;
        copy.sync()
    }

    /// Unpublished transcript removal requires both the original inode proof and exact
    /// complete bytes. User truncation, replacement and symlinks all refuse recovery.
    pub(crate) fn discard_conversation(&self, ownership: &[u8]) -> Result<(), RpcError> {
        let copy = RetainedCopy::read(ownership)?;
        let owner = RetainedCopy::metadata(&copy.owner)?;
        if let Some(actual) = RetainedCopy::metadata(&copy.path)? {
            if !owner
                .as_ref()
                .is_some_and(|owner| RetainedCopy::same_file(owner, &actual))
                || io(&copy.path, "read path", || std::fs::read(&copy.path))?
                    != copy.text.as_bytes()
            {
                return Err(RpcError::conflict(
                    "retained conversation ownership or contents changed; preserving it",
                ));
            }
            io(&copy.path, "remove path", || {
                std::fs::remove_file(&copy.path)
            })?;
            copy.sync()?;
        }
        if owner.is_some() {
            // No transcript existed during an interrupted scratch write. Only its exact
            // reserved prefix is ours; an unrelated scratch replacement stays untouched.
            let actual = io(&copy.owner, "read owner", || std::fs::read(&copy.owner))?;
            if !copy.text.as_bytes().starts_with(&actual) {
                return Err(RpcError::conflict(
                    "retained conversation ownership changed; preserving it",
                ));
            }
            io(&copy.owner, "remove owner", || {
                std::fs::remove_file(&copy.owner)
            })?;
            copy.sync()?;
        }
        Ok(())
    }

    /// Publication owns the transcript now. Release only the proof link, accepting user
    /// edits to the published inode and safely repeating after a crash during release.
    pub(crate) fn finish_conversation(&self, ownership: &[u8]) -> Result<(), RpcError> {
        let copy = RetainedCopy::read(ownership)?;
        let Some(owner) = RetainedCopy::metadata(&copy.owner)? else {
            return Ok(());
        };
        if let Some(actual) = RetainedCopy::metadata(&copy.path)? {
            if !RetainedCopy::same_file(&owner, &actual) {
                return Err(RpcError::conflict(
                    "retained conversation ownership changed; preserving proof",
                ));
            }
        } else if io(&copy.owner, "read owner", || std::fs::read(&copy.owner))?
            != copy.text.as_bytes()
        {
            return Err(RpcError::conflict(
                "retained conversation proof changed; preserving it",
            ));
        }
        io(&copy.owner, "remove owner", || {
            std::fs::remove_file(&copy.owner)
        })?;
        copy.sync()
    }
}

// Claude Code windows, rather than the API's maximum: 4.6 requires [1m].
// https://code.claude.com/docs/en/model-config#extended-context (2026-10-18).
// https://platform.claude.com/docs/en/models/overview (Haiku 4.5: 200k).
// Exact known ids only: a future model or gateway alias has no invented limit.
pub(super) fn context_limit(model: &str) -> Option<u64> {
    match model {
        "claude-haiku-4-5"
        | "claude-haiku-4-5-20251001"
        | "claude-sonnet-4-5"
        | "claude-sonnet-4-5-20250929"
        | "claude-opus-4-5"
        | "claude-opus-4-5-20251101"
        | "claude-opus-4-6"
        | "claude-sonnet-4-6" => Some(200_000),
        "claude-opus-4-6[1m]"
        | "claude-sonnet-4-6[1m]"
        | "claude-opus-4-7"
        | "claude-opus-4-8"
        | "claude-opus-5"
        | "claude-opus-5-5"
        | "claude-sonnet-5"
        | "claude-sonnet-5-5"
        | "claude-haiku-5-5"
        | "claude-fable-5"
        | "claude-fable-5-1" => Some(1_000_000),
        _ => None,
    }
}

// Same pattern as moo.md hunch/hooks/tend.tsx CARD_RE, with multiline ^ instead of lookbehind.
static CARD_RE: LazyLock<Result<Regex, regex::Error>> =
    LazyLock::new(|| Regex::new(r"(?m)^```card[^\S\n]*\n([\s\S]*?)\n```[^\S\n]*\n?"));

/// `value[key]` without the panic: a missing key or a non-object reads as `null`.
pub(super) fn at<'a>(value: &'a Value, key: &str) -> &'a Value {
    static NULL: Value = Value::Null;
    value.get(key).unwrap_or(&NULL)
}

pub(super) fn merge_cards(card: &mut ConversationCard, text: &str) -> Result<(), regex::Error> {
    let card_re = CARD_RE.as_ref().map_err(Clone::clone)?;
    // Forward overwrite is equivalent to latestCard's reverse first-write: absent/invalid
    // keys do nothing, and a present [] replaces the old facts before omission on the wire.
    for block in card_re.captures_iter(text) {
        let Some(body) = block.get(1) else {
            continue;
        };
        let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(body.as_str()) else {
            continue;
        };
        for (key, target) in [
            ("intent", &mut card.intent),
            ("shape", &mut card.shape),
            ("outcome", &mut card.outcome),
        ] {
            if let Some(value) = fields
                .get(key)
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
            {
                *target = Some(value.to_owned());
            }
        }
        if let Some(facts) = fields.get("facts").and_then(Value::as_array) {
            card.facts = Some(
                facts
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(str::to_owned)
                    .collect(),
            );
        }
    }
    Ok(())
}

/// A2681d: the parts Claude Code listed in a `/context` record, by the category names observed
/// in 2.1.296; a category it does not list is omitted, never estimated.
pub(super) fn measured_parts(categories: &Value) -> Vec<ContextPart> {
    [
        ("System prompt", ContextPartKind::System),
        ("System tools", ContextPartKind::Tools),
        ("Memory files", ContextPartKind::Files),
        ("Messages", ContextPartKind::Conversation),
    ]
    .into_iter()
    .filter_map(|(name, kind)| {
        let tokens = categories
            .as_array()?
            .iter()
            .find(|c| c["name"] == name && c["kind"] == "used")?["tokens"]
            .as_u64()?;
        Some(ContextPart { kind, tokens })
    })
    .collect()
}

/// A2681d: the measured parts plus one `Other` remainder, or none when they exceed `used`.
pub(super) fn context_parts(used: u64, mut parts: Vec<ContextPart>) -> Option<Vec<ContextPart>> {
    let sum = parts
        .iter()
        .try_fold(0u64, |sum, part| sum.checked_add(part.tokens))?;
    if parts.is_empty() || sum > used {
        return None;
    }
    if used > sum {
        parts.push(ContextPart {
            kind: ContextPartKind::Other,
            tokens: used - sum,
        });
    }
    Some(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn u3082d_io_errors_name_their_paths() {
        let root = tempfile::tempdir().unwrap();
        let launcher = Launcher::new(
            "unused",
            root.path().join("config.json"),
            "unused".into(),
            None,
        );
        let (_, ownership) = launcher.prepare_conversation(root.path(), b"{}\n").unwrap();
        let copy = RetainedCopy::read(&ownership).unwrap();
        for operation in [
            "create directory",
            "create temporary file",
            "write temporary file",
            "sync temporary file",
            "persist temporary file",
            "write ownership",
            "sync ownership",
            "link ownership",
            "read path",
            "read owner",
            "remove path",
            "remove owner",
            "sync directory",
        ] {
            if operation.starts_with("read ") || operation.starts_with("remove ") {
                launcher.write_conversation(&ownership).unwrap();
            }
            if operation == "read owner" {
                std::fs::remove_file(&copy.path).unwrap();
            }
            IO_FAILURE.with(|fault| fault.set(Some(operation)));
            let result = if operation.contains("temporary") || operation == "create directory" {
                launcher.copy_conversation(root.path(), b"{}\n").map(|_| ())
            } else if operation.starts_with("read ") || operation.starts_with("remove ") {
                launcher.discard_conversation(&ownership)
            } else {
                launcher.write_conversation(&ownership)
            };
            IO_FAILURE.with(|fault| fault.set(None));
            let error = result.unwrap_err();
            assert!(
                error
                    .message
                    .contains(&format!("injected {operation} failure")),
                "{operation}: {error:?}"
            );
            let expected = if operation.ends_with("owner") || operation.contains("ownership") {
                &copy.owner
            } else if operation.ends_with("path") {
                &copy.path
            } else {
                copy.path.parent().unwrap()
            };
            assert!(
                error.message.contains(&expected.display().to_string()),
                "{operation}: {error:?}"
            );
            if operation == "link ownership" {
                assert!(error.message.contains(&copy.path.display().to_string()));
            }
            if operation == "persist temporary file" {
                assert!(
                    error.message.contains(".tmp") && error.message.contains(".jsonl"),
                    "{error:?}"
                );
            }
            // A partial write from this fault must not mask the next injected failure.
            for path in [&copy.path, &copy.owner] {
                if path.try_exists().unwrap() {
                    std::fs::remove_file(path).unwrap();
                }
            }
        }
    }

    #[test]
    fn u4251c_retained_copy_is_sdk_readable() {
        let dir = tempfile::tempdir().unwrap();
        let launcher = Launcher::new(
            "unused",
            dir.path().join("config.json"),
            "unused".into(),
            None,
        );
        let original = "12345678-1234-4234-8234-123456789abc";
        let path = dir
            .path()
            .join("projects/historical-location")
            .join(format!("{original}.jsonl"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mark = format!(
            "{{\"sessionId\":\"{original}\",\"message\":\"at Mark\"}}\n{{\"type\":\"system\"}}\n"
        );
        let before = format!("{mark}{{\"message\":\"after mark\"}}\n");
        std::fs::write(&path, &before).unwrap();
        assert_eq!(
            launcher.record_conversation(dir.path(), original).unwrap(),
            before.as_bytes()
        );
        let id = launcher
            .copy_conversation(dir.path(), mark.as_bytes())
            .unwrap();
        assert_ne!(id, original);
        let copied = launcher.record_conversation(dir.path(), &id).unwrap();
        let records: Vec<Value> = String::from_utf8(copied)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            records,
            vec![
                serde_json::json!({"sessionId": id, "message": "at Mark"}),
                serde_json::json!({"type": "system"})
            ]
        );
        assert_eq!(std::fs::read(&path).unwrap(), before.as_bytes());
    }

    #[test]
    fn u2875c_copy_recovery_preserves_replaced_or_truncated_user_files() {
        for replace in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let launcher = Launcher::new(
                "unused",
                dir.path().join("config.json"),
                dir.path().join("rup"),
                None,
            );
            let (id, ownership) = launcher
                .prepare_conversation(dir.path(), b"{\"sessionId\":\"external\"}\n")
                .unwrap();
            launcher.write_conversation(&ownership).unwrap();
            let path = launcher.conversation_path(dir.path(), &id).unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let changed = if replace {
                std::fs::remove_file(&path).unwrap();
                bytes
            } else {
                bytes[..1].to_vec()
            };
            std::fs::write(&path, &changed).unwrap();
            assert!(launcher.discard_conversation(&ownership).is_err());
            assert_eq!(std::fs::read(path).unwrap(), changed);
        }
    }
}
