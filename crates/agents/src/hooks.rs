use std::path::Path;

use serde_json::{Map, Value};

use crate::{Seen, agy, claude_code, codex, opencode};

pub(crate) const LIMIT: u32 = 5;
pub(crate) const TURN_END_LIMIT: u32 = 60;

pub(crate) fn see(payload: &Value) -> Seen<'_> {
    agy::see(payload)
        .or_else(|| codex::see(payload))
        .or_else(|| opencode::see(payload))
        .unwrap_or_else(|| claude_code::see(payload))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Writes {
    pub(crate) paths: Vec<String>,
    pub(crate) before: Vec<String>,
    pub(crate) shell: Option<Shell>,
}

impl Writes {
    pub(crate) fn shell(event: Option<&str>, before: &str, after: &str) -> Self {
        let shell = match event {
            Some(event) if event == before => Some(Shell::Started),
            Some(event) if event == after => Some(Shell::Ended),
            _ => None,
        };
        Self {
            shell,
            ..Self::default()
        }
    }

    pub(crate) fn ahead(self) -> Self {
        Self {
            before: self.paths,
            paths: Vec::new(),
            shell: self.shell,
        }
    }

    pub(crate) fn files<'a>(named: impl Iterator<Item = &'a str>, cwd: Option<&str>) -> Self {
        let cwd = cwd.map(Path::new).filter(|dir| dir.is_absolute());
        let mut paths: Vec<String> = named
            .map(Path::new)
            .filter_map(|path| {
                let absolute = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    cwd?.join(path)
                };
                Some(absolute.to_string_lossy().into_owned())
            })
            .collect();
        paths.sort();
        paths.dedup();
        Self {
            paths,
            ..Self::default()
        }
    }
}

pub(crate) const LAUNCH_MARK: &str = "roundupLaunch";

pub(crate) fn resumed(payload: &Value) -> bool {
    text(payload, LAUNCH_MARK) == Some("resume")
}

pub(crate) fn text<'a>(payload: &'a Value, field: &str) -> Option<&'a str> {
    payload.get(field).and_then(Value::as_str)
}

pub(crate) fn heads(payload: &Value, fields: &[(&str, usize)]) -> Map<String, Value> {
    fields
        .iter()
        .filter_map(|&(field, max)| {
            let head: String = text(payload, field)?.chars().take(max).collect();
            Some((field.to_owned(), Value::from(head)))
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shell {
    Started,
    Ended,
}

pub(crate) fn writes(payload: &Value) -> Writes {
    if agy::owns(payload) {
        agy::writes(payload)
    } else if codex::owns(payload) {
        codex::writes(payload)
    } else if opencode::owns(payload) {
        opencode::writes(payload)
    } else {
        claude_code::toolcall::writes(payload)
    }
}

pub fn cut_payload(payload: &Value) -> Value {
    if agy::owns(payload) {
        agy::cut(payload)
    } else if codex::owns(payload) {
        codex::cut(payload)
    } else if opencode::owns(payload) {
        opencode::cut(payload)
    } else {
        claude_code::cut::payload(payload)
    }
}

impl crate::core::State<'_> {
    pub(crate) fn hooks_wake(&self, id: &str, payload: &serde_json::Value) -> bool {
        agy::hook::owns(payload)
            || crate::codex::owns(payload)
            || payload
                .get("hook_event_name")
                .and_then(serde_json::Value::as_str)
                == Some("SessionStart")
                && crate::rail::agent_id(id)
                    .ok()
                    .and_then(|agent| self.rail().node(agent).ok())
                    .is_some_and(|node| node.engine().as_deref() == Some("codex"))
    }
}
