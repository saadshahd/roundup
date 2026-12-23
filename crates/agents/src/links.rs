use async_trait::async_trait;
use contracts::links::{LinkSet, LinksEvent};
use contracts::{Actor, EventData};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use crate::{Shared, claude_code};

#[async_trait]
pub trait LinksModel: Send + Sync {
    async fn links(&self, text: &str, last: &LinkSet) -> Result<LinkSet, String>;
}

#[cfg(test)]
pub(crate) struct Absent;

#[cfg(test)]
#[async_trait]
impl LinksModel for Absent {
    async fn links(&self, _text: &str, _last: &LinkSet) -> Result<LinkSet, String> {
        Err("no model".into())
    }
}

#[derive(Default)]
pub(crate) struct Links {
    header_off: std::sync::atomic::AtomicBool,
    sets: Mutex<HashMap<String, LinkSet>>,
    read: Mutex<HashMap<String, (PathBuf, u64)>>,
}

#[derive(Serialize, Deserialize)]
struct Cursor {
    path: PathBuf,
    offset: u64,
}

impl Cursor {
    fn file(dir: &Path, id: &str) -> Option<PathBuf> {
        id.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
            .then(|| dir.join("agents").join(format!("{id}.links.json")))
    }

    fn load(dir: &Path, id: &str) -> Option<(PathBuf, u64)> {
        let cursor: Self =
            serde_json::from_slice(&std::fs::read(Self::file(dir, id)?).ok()?).ok()?;
        Some((cursor.path, cursor.offset))
    }

    fn save(dir: &Path, id: &str, path: &Path, offset: u64) {
        let (Some(file), Ok(value)) = (
            Self::file(dir, id),
            serde_json::to_value(Self {
                path: path.to_owned(),
                offset,
            }),
        ) else {
            return;
        };
        let _ = crate::launch_files::replace_file(&file, &value);
    }
}

impl Links {
    pub(crate) fn get(&self, id: &str) -> LinkSet {
        self.sets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .cloned()
            .unwrap_or_default()
    }

    pub(crate) fn forget(&self, id: &str) {
        self.sets
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        self.read
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
    }

    fn turn_text(&self, dir: &Path, id: &str, path: PathBuf) -> String {
        let mut read = self.read.lock().unwrap_or_else(|e| e.into_inner());
        let known = match read.get(id) {
            Some(known) => Some(known.clone()),
            None => Cursor::load(dir, id),
        };
        let from = known
            .filter(|(known, _)| *known == path)
            .map_or(0, |(_, offset)| offset);
        let (text, next) = claude_code::links::turn_text(&path, from);
        if next != from {
            Cursor::save(dir, id, &path, next);
        }
        read.insert(id.to_owned(), (path, next));
        text
    }
}

const LOG_LINES: usize = 200;

fn named_cause(cause: &str) -> Option<String> {
    let cause = cause.split_whitespace().collect::<Vec<_>>().join(" ");
    if cause.is_empty() {
        return None;
    }
    let status = cause.strip_prefix("exit: ").and_then(|rest| {
        rest.strip_prefix("exit status")
            .or_else(|| rest.strip_prefix("signal"))
    });
    let alone = status.is_some_and(|rest| {
        rest.chars()
            .all(|c| c.is_ascii_digit() || ":()_ ".contains(c) || c.is_ascii_uppercase())
    });
    Some(if alone {
        "no cause: the call exited without output".to_owned()
    } else {
        cause
    })
}

fn counted(line: &str) -> (&str, usize) {
    line.rsplit_once(" x")
        .and_then(|(rest, n)| Some((rest, n.parse().ok()?)))
        .unwrap_or((line, 1))
}

pub(crate) fn log_failure(path: &Path, id: &str, name: &str, effect: &str, cause: &str) {
    let Some(cause) = named_cause(cause) else {
        return;
    };
    let now = time::OffsetDateTime::now_utc()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default();
    let body = format!("agent {id} ({name}): {effect}: {cause}");
    let old = std::fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().collect();
    let mut count = 1;
    if let Some(last) = lines.last().copied() {
        let (rest, n) = counted(last);
        if rest.split_once(' ').is_some_and(|(_, tail)| tail == body) {
            count = n + 1;
            lines.pop();
        }
    }
    let line = if count > 1 {
        format!("{now} {body} x{count}")
    } else {
        format!("{now} {body}")
    };
    log::warn!("agents: {line}");
    let kept = lines.split_at(lines.len().saturating_sub(LOG_LINES - 1)).1;
    let mut text = kept.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = std::fs::write(path, format!("{text}{line}\n"));
}

impl Links {
    pub(crate) fn header_on(&self) -> bool {
        !self.header_off.load(std::sync::atomic::Ordering::Relaxed)
    }

    pub(crate) fn set_header(&self, on: bool) {
        self.header_off
            .store(!on, std::sync::atomic::Ordering::Relaxed);
    }
}

impl Shared {
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) fn read_links(&self, id: &str, payload: &serde_json::Value) {
        let seen = crate::hooks::see(payload);
        let (Some(path), "Stop") = (seen.transcript, seen.name) else {
            return;
        };
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let id = id.to_owned();
        tokio::spawn(async move {
            let reader = Arc::clone(&shared);
            let name = id.clone();
            let Ok(text) = tokio::task::spawn_blocking(move || {
                let dir = reader.rail_view.data_dir.clone();
                reader.events.links.turn_text(&dir, &name, path)
            })
            .await
            else {
                return;
            };
            let last = shared.events.links.get(&id);
            let dir = shared.dir_of(&id).await.ok().map(PathBuf::from);
            match claude_code::links::answer(
                &*shared.events.links_model,
                shared.events.links.header_on(),
                &text,
                &last,
                dir.as_deref(),
            )
            .await
            {
                Ok(None) => {}
                Ok(Some(set)) => {
                    shared
                        .events
                        .links
                        .sets
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(id.clone(), set.clone());
                    shared.bus.emit(
                        Actor::daemon(),
                        EventData::AgentLinks(Box::new(LinksEvent { id, set })),
                    );
                }
                Err(err) => shared.log_links_failure(&id, &err),
            }
        });
    }
}

impl Shared {
    pub(crate) fn log_links_failure(&self, id: &str, cause: &str) {
        let name = self.rail().name_or_gone(id).unwrap_or_default();
        log_failure(
            &self.rail_view.data_dir.join("links.log"),
            id,
            &name,
            "its links stay as they were",
            cause,
        );
    }
}

#[cfg(test)]
mod cursor_tests {
    use super::*;

    fn line(text: &str) -> String {
        format!("{{\"message\":{{\"content\":\"{text}\"}}}}\n")
    }

    #[test]
    fn tr8929c_a_restart_reads_links_text_only_after_the_stored_offset() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("agents")).unwrap();
        let path = dir.path().join("record.jsonl");
        std::fs::write(&path, line("one")).unwrap();
        assert_eq!(
            Links::default().turn_text(dir.path(), "00000001-aaaa", path.clone()),
            "one\n"
        );

        let mut grown = std::fs::read(&path).unwrap();
        grown.extend(line("two").bytes());
        std::fs::write(&path, grown).unwrap();
        assert_eq!(
            Links::default().turn_text(dir.path(), "00000001-aaaa", path),
            "two\n"
        );
    }
}
