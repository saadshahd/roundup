//! U7889a: the shell commands an Agent printed, read from its conversation record. Claude Code
//! prints a fenced block without its fences, so the screen cannot say which lines were a block.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Launcher;
use super::overview_cache::epoch_secs;
use rpc::RpcError;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const LABELS: [&str; 4] = ["sh", "bash", "zsh", "shell"];

/// The commands of every shell block in one text, in order: a leading `$ ` dropped, a line
/// ending in `\` joined with the next.
fn commands_of(text: &str, out: &mut Vec<String>) {
    let mut shell = None;
    let mut pending: Option<String> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(label) = trimmed.strip_prefix("```") {
            if shell.is_none() {
                shell = Some(
                    LABELS
                        .iter()
                        .any(|known| known.eq_ignore_ascii_case(label.trim())),
                );
            } else {
                shell = None;
            }
            out.extend(pending.take());
            continue;
        }
        if shell != Some(true) {
            continue;
        }
        let line = trimmed.strip_prefix("$ ").unwrap_or(trimmed);
        let joined = match pending.take() {
            Some(before) => format!("{before} {line}"),
            None => line.to_owned(),
        };
        match joined.strip_suffix('\\') {
            Some(open) => pending = Some(open.trim_end().to_owned()),
            None if joined.is_empty() => {}
            None => out.push(joined),
        }
    }
    out.extend(pending);
}

/// Add the commands of every assistant text in `record` to `found`, each once; returns the lines
/// parsed.
fn collect(record: &[u8], found: &mut Vec<String>) -> usize {
    let mut parsed = 0;
    for line in record
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
    {
        parsed += 1;
        let Ok(entry) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if entry.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        let content = entry.pointer("/message/content").and_then(Value::as_array);
        for part in content.into_iter().flatten() {
            let is_text = part.get("type").and_then(Value::as_str) == Some("text");
            if let Some(text) = part.get("text").and_then(Value::as_str).filter(|_| is_text) {
                let mut commands = Vec::new();
                commands_of(text, &mut commands);
                for command in commands {
                    if !found.contains(&command) {
                        found.push(command);
                    }
                }
            }
        }
    }
    parsed
}

/// RWM1c: what one conversation record's last read found, so the next parses only what it gained.
#[derive(Serialize, Deserialize)]
struct Seen {
    inode: u64,
    len: u64,
    offset: u64,
    commands: Vec<String>,
    /// The list the last Event carried, so an Event goes out only when the list differs.
    #[serde(skip)]
    told: Vec<String>,
    /// TR8929e: when the last read that parsed bytes happened.
    read_at: Option<std::time::SystemTime>,
}

#[derive(Default)]
pub(super) struct PrintedCache {
    records: Mutex<HashMap<PathBuf, Seen>>,
    /// Where each saved conversation lives; resolving one starts the SDK's sidecar.
    paths: Mutex<HashMap<String, PathBuf>>,
    parsed: AtomicUsize,
}

/// A printed-command list with the second it was read.
type ReadList = (Vec<String>, Option<u64>);

impl Seen {
    /// TR8929c: where the Agent keeps what its last read left, so a restart parses only after it.
    fn path(dir: &Path, id: &str) -> Option<PathBuf> {
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            .then(|| dir.join(format!("{id}.printed.json")))
    }

    fn load(dir: &Path, id: &str) -> Option<Self> {
        serde_json::from_slice(&std::fs::read(Self::path(dir, id)?).ok()?).ok()
    }

    fn save(&self, dir: &Path, id: &str) {
        let Some(path) = Self::path(dir, id) else {
            return;
        };
        if let Ok(value) = serde_json::to_value(self) {
            // A snapshot that cannot be written only costs the next restart a whole read.
            let _ = crate::launch_files::replace_file(&path, &value);
        }
    }
}

impl PrintedCache {
    /// Bring the record at `path` up to date and hand its state to `take`. A record that grew is
    /// parsed from where the last read ended; one that shrank or was replaced, whole.
    fn advance<T>(
        &self,
        stored: Option<(&Path, &str)>,
        path: &Path,
        take: impl FnOnce(&mut Seen) -> T,
    ) -> Result<T, RpcError> {
        let fail = |err: std::io::Error| RpcError::internal(format!("{}: {err}", path.display()));
        let meta = std::fs::metadata(path).map_err(fail)?;
        let mut records = self.records.lock().unwrap_or_else(|e| e.into_inner());
        let seen = records.entry(path.to_owned()).or_insert_with(|| {
            stored
                .and_then(|(dir, id)| Seen::load(dir, id))
                .unwrap_or(Seen {
                    inode: meta.ino(),
                    len: 0,
                    offset: 0,
                    commands: Vec::new(),
                    told: Vec::new(),
                    read_at: None,
                })
        });
        if seen.inode != meta.ino() || meta.len() < seen.offset {
            *seen = Seen {
                inode: meta.ino(),
                len: 0,
                offset: 0,
                commands: Vec::new(),
                told: std::mem::take(&mut seen.told),
                read_at: None,
            };
        }
        if meta.len() == seen.len && seen.offset > 0 {
            return Ok(take(seen));
        }
        let mut file = std::fs::File::open(path).map_err(fail)?;
        file.seek(SeekFrom::Start(seen.offset)).map_err(fail)?;
        let mut gained = Vec::new();
        file.read_to_end(&mut gained).map_err(fail)?;
        // Claude appends records; a concurrent incomplete last one belongs to the next read.
        let end = gained
            .iter()
            .rposition(|b| *b == b'\n')
            .map_or(0, |end| end + 1);
        if end == 0 && seen.offset == 0 {
            return Err(RpcError::internal(
                "saved conversation has no complete records",
            ));
        }
        let parsed = collect(gained.get(..end).unwrap_or_default(), &mut seen.commands);
        self.parsed.fetch_add(parsed, Ordering::Relaxed);
        seen.offset += end as u64;
        seen.len = meta.len();
        seen.read_at = Some(std::time::SystemTime::now());
        if let (true, Some((dir, id))) = (end > 0, stored) {
            seen.save(dir, id);
        }
        Ok(take(seen))
    }

    /// Every shell command the record at `path` printed, in order, each once.
    fn read(&self, stored: Option<(&Path, &str)>, path: &Path) -> Result<Vec<String>, RpcError> {
        self.advance(stored, path, |seen| seen.commands.clone())
    }

    fn read_at(&self, path: &Path) -> Option<std::time::SystemTime> {
        self.records
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .and_then(|seen| seen.read_at)
    }

    /// OC8788d: the list, and the time of its read, when it differs from the last one this
    /// returned, else none.
    fn changed(
        &self,
        stored: Option<(&Path, &str)>,
        path: &Path,
    ) -> Result<Option<ReadList>, RpcError> {
        self.advance(stored, path, |seen| {
            (seen.told != seen.commands).then(|| {
                seen.told = seen.commands.clone();
                (seen.commands.clone(), seen.read_at.map(epoch_secs))
            })
        })
    }

    fn path_of(&self, launcher: &Launcher, cwd: &Path, id: &str) -> Result<PathBuf, RpcError> {
        let mut paths = self.paths.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(path) = paths.get(id) {
            return Ok(path.clone());
        }
        let path = launcher.conversation_path(cwd, id)?;
        paths.insert(id.to_owned(), path.clone());
        Ok(path)
    }
}

impl Launcher {
    /// The shell commands the conversation `id` printed; a missing record is an error, as for
    /// every read of a saved conversation.
    pub fn printed_commands(&self, cwd: &Path, id: &str) -> Result<Vec<String>, RpcError> {
        let dir = self.read_cache();
        let path = self.printed.path_of(self, cwd, id)?;
        self.printed.read(dir.map(|dir| (dir, id)), &path)
    }

    /// TR8929e: as `printed_commands`, with the time of the read, in seconds since the Unix epoch.
    pub fn printed_commands_read(
        &self,
        cwd: &Path,
        id: &str,
    ) -> Result<(Vec<String>, Option<u64>), RpcError> {
        let dir = self.read_cache();
        let path = self.printed.path_of(self, cwd, id)?;
        let commands = self.printed.read(dir.map(|dir| (dir, id)), &path)?;
        Ok((commands, self.printed.read_at(&path).map(epoch_secs)))
    }

    /// The commands of the record at `path`, read on from where the last read of it ended.
    pub fn printed_commands_at(&self, path: &Path) -> Result<Vec<String>, RpcError> {
        self.printed.read(None, path)
    }

    /// TR8929e: when the read behind the list of the record at `path` happened.
    pub fn printed_read_at(&self, path: &Path) -> Option<std::time::SystemTime> {
        self.printed.read_at(path)
    }

    /// OC8788d: the commands of the record at `path` when they differ from the last list this
    /// returned for it, else none. The read's offset is kept with Agent `id`.
    pub fn printed_changed_at(&self, id: &str, path: &Path) -> Result<Option<ReadList>, RpcError> {
        let dir = self.read_cache();
        self.printed.changed(dir.map(|dir| (dir, id)), path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commands(record: &[u8]) -> Vec<String> {
        let mut found = Vec::new();
        collect(record, &mut found);
        found
    }

    fn record(text: &str) -> Vec<u8> {
        let entry = serde_json::json!({"type":"assistant","message":{"content":[{"type":"text","text":text}]}});
        format!("{entry}\n").into_bytes()
    }

    #[test]
    fn u7889a_only_shell_blocks_give_commands_with_the_dollar_dropped_and_continuations_joined() {
        let text = "Run:\n```bash\n$ brew upgrade ollama && brew services restart ollama\n\nollama run inkling-2-mini\n```\nthen `ls` and\n```ts\nconst x = 1;\n```\n```sh\ncargo build \\\n  --release\n```\nprose line";
        assert_eq!(
            commands(&record(text)),
            [
                "brew upgrade ollama && brew services restart ollama",
                "ollama run inkling-2-mini",
                "cargo build --release",
            ]
        );
    }

    #[test]
    fn rwm1c_a_second_read_parses_only_what_the_record_gained() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.jsonl");
        let cache = PrintedCache::default();
        std::fs::write(&path, record("```sh\none\n```")).unwrap();
        assert_eq!(cache.read(None, &path).unwrap(), ["one"]);
        assert_eq!(cache.parsed.load(Ordering::Relaxed), 1);

        assert_eq!(cache.read(None, &path).unwrap(), ["one"]);
        assert_eq!(
            cache.parsed.load(Ordering::Relaxed),
            1,
            "no growth parses nothing"
        );

        let mut grown = std::fs::read(&path).unwrap();
        grown.extend(record("```sh\ntwo\n```"));
        std::fs::write(&path, grown).unwrap();
        assert_eq!(cache.read(None, &path).unwrap(), ["one", "two"]);
        assert_eq!(
            cache.parsed.load(Ordering::Relaxed),
            2,
            "only the new entry"
        );

        std::fs::write(&path, record("```sh\nthree\n```")).unwrap();
        assert_eq!(cache.read(None, &path).unwrap(), ["three"]);
        assert_eq!(
            cache.parsed.load(Ordering::Relaxed),
            3,
            "a shorter record parses whole"
        );
    }

    #[test]
    fn tr8929c_a_restart_parses_printed_commands_only_after_the_stored_offset() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.jsonl");
        let stored = Some((dir.path(), "00000001-aaaa"));
        std::fs::create_dir_all(dir.path().join("agents")).unwrap();
        std::fs::write(&path, record("```sh\none\n```")).unwrap();
        assert_eq!(
            PrintedCache::default().read(stored, &path).unwrap(),
            ["one"]
        );

        let mut grown = std::fs::read(&path).unwrap();
        grown.extend(record("```sh\ntwo\n```"));
        std::fs::write(&path, grown).unwrap();
        let restarted = PrintedCache::default();
        assert_eq!(restarted.read(stored, &path).unwrap(), ["one", "two"]);
        assert_eq!(restarted.parsed.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn oc8788e_a_list_is_told_once_and_again_only_when_it_changes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.jsonl");
        let cache = PrintedCache::default();
        std::fs::write(&path, record("```sh\none\n```")).unwrap();
        assert_eq!(
            cache.changed(None, &path).unwrap().map(|(list, _)| list),
            Some(vec!["one".to_owned()])
        );
        assert_eq!(cache.changed(None, &path).unwrap(), None);

        let mut grown = std::fs::read(&path).unwrap();
        grown.extend(record("prose only"));
        std::fs::write(&path, &grown).unwrap();
        assert_eq!(cache.changed(None, &path).unwrap(), None, "no new command");

        grown.extend(record("```sh\ntwo\n```"));
        std::fs::write(&path, grown).unwrap();
        assert_eq!(
            cache.changed(None, &path).unwrap().map(|(list, _)| list),
            Some(vec!["one".to_owned(), "two".to_owned()])
        );
    }
}
