use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::LazyLock,
};

const READ_BOUND: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Named {
    pub(crate) port: u16,
    pub(crate) url: String,
    pub(crate) name: Option<String>,
}

const LOCAL: &str = r"https?://(?:localhost|127\.0\.0\.1|\[::1\]):(\d{1,5})";

static FIND: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"(?i)\[(?P<name>[^\]\n]*)\]\((?P<md>[^\s)]+)\)|(?P<bare>{LOCAL}(?:[/?#][^\s<>"'`()\[\]]*)?)"#
    ))
});

static ADDRESS: LazyLock<Result<Regex, regex::Error>> =
    LazyLock::new(|| Regex::new(&format!(r"(?i)^{LOCAL}(?:[/?#]|$)")));

fn named(url: &str, name: Option<&str>) -> Option<Named> {
    let url = url.trim_end_matches(['.', ',', ';', ':', '!', '?', '\'', '"']);
    let port = ADDRESS
        .as_ref()
        .ok()?
        .captures(url)?
        .get(1)?
        .as_str()
        .parse::<u16>()
        .ok()
        .filter(|port| *port != 0)?;
    url::Url::parse(url).ok()?;
    Some(Named {
        port,
        url: url.to_owned(),
        name: name
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned),
    })
}

pub(crate) fn addresses(text: &str) -> Vec<Named> {
    let Ok(find) = FIND.as_ref() else {
        return Vec::new();
    };
    find.captures_iter(text)
        .filter_map(|found| {
            if let Some(url) = found.name("md") {
                named(url.as_str(), found.name("name").map(|name| name.as_str()))
            } else {
                named(found.name("bare")?.as_str(), None)
            }
        })
        .collect()
}

pub(crate) fn assistant_text(path: &Path, from: u64) -> (String, u64) {
    let read = || -> std::io::Result<(String, u64)> {
        let mut file = std::fs::File::open(path)?;
        let end = file.seek(SeekFrom::End(0))?;
        let mut start = from.min(end);
        let skipped = end - start > READ_BOUND;
        if skipped {
            start = end - READ_BOUND;
        }
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.take(end - start).read_to_end(&mut bytes)?;
        let complete = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        let mut lines = bytes
            .get(..complete)
            .unwrap_or_default()
            .split(|b| *b == b'\n');
        if skipped {
            lines.next();
        }
        let mut text = String::new();
        for line in lines {
            if let Ok(record) = serde_json::from_slice::<Value>(line)
                && is_assistant(&record)
                && let Some(content) = record.pointer("/message/content")
            {
                collect(content, &mut text);
            }
        }
        Ok((text, start + u64::try_from(complete).unwrap_or(0)))
    };
    read().unwrap_or_else(|_| (String::new(), from))
}

fn is_assistant(record: &Value) -> bool {
    record.get("type").and_then(Value::as_str) == Some("assistant")
        || record.pointer("/message/role").and_then(Value::as_str) == Some("assistant")
}

fn collect(content: &Value, text: &mut String) {
    match content {
        Value::String(part) => {
            text.push_str(part);
            text.push('\n');
        }
        Value::Array(parts) => {
            for part in parts {
                if part.get("type").and_then(Value::as_str) == Some("text")
                    && let Some(Value::String(block)) = part.get("text")
                {
                    text.push_str(block);
                    text.push('\n');
                }
            }
        }
        _ => {}
    }
}
