use regex::Regex;
use serde_json::Value;
use std::{
    io::{Read, Seek, SeekFrom},
    path::Path,
    sync::LazyLock,
};

const READ_BOUND: u64 = 512 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Address {
    pub(crate) port: u16,
    pub(crate) url: String,
    pub(crate) name: Option<String>,
}

static ADDRESS: LazyLock<Result<Regex, regex::Error>> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)(?:\[(?P<name>[^\]\n]+)\]\(\s*)?(?P<url>https?://(?:localhost|127\.0\.0\.1|\[::1\]):(?P<port>\d{1,5})(?:[/?#][^\s<>"'`)\]]*)?)"#,
    )
});

pub(crate) fn addresses(text: &str) -> Vec<Address> {
    let Ok(re) = ADDRESS.as_ref() else {
        return Vec::new();
    };
    let mut found: Vec<Address> = Vec::new();
    for caps in re.captures_iter(text) {
        let (Some(url), Some(port)) = (caps.name("url"), caps.name("port")) else {
            continue;
        };
        let Some(port) = port.as_str().parse::<u16>().ok().filter(|port| *port > 0) else {
            continue;
        };
        let url = url
            .as_str()
            .trim_end_matches(['.', ',', ';', ':', '!', '?'])
            .to_owned();
        let name = caps
            .name("name")
            .map(|name| name.as_str().trim().to_owned())
            .filter(|name| !name.is_empty());
        found.retain(|each| each.port != port);
        found.push(Address { port, url, name });
    }
    found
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
                && record.get("type").and_then(Value::as_str) == Some("assistant")
                && let Some(content) = record.pointer("/message/content")
            {
                collect(content, &mut text);
            }
        }
        Ok((text, start + u64::try_from(complete).unwrap_or(0)))
    };
    read().unwrap_or_else(|_| (String::new(), from))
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
                    && let Some(Value::String(part)) = part.get("text")
                {
                    text.push_str(part);
                    text.push('\n');
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(port: u16, url: &str, name: Option<&str>) -> Address {
        Address {
            port,
            url: url.into(),
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn lks2_a_local_address_with_a_port_is_named_and_the_last_per_port_wins() {
        let text = "[Links strip draft](http://localhost:5312/a?x=1) and http://127.0.0.1:3000/. \
            Later http://localhost:5312/b, and http://[::1]:8080 plus https://localhost:9.";
        assert_eq!(
            addresses(text),
            vec![
                at(3000, "http://127.0.0.1:3000/", None),
                at(5312, "http://localhost:5312/b", None),
                at(8080, "http://[::1]:8080", None),
                at(9, "https://localhost:9", None),
            ]
        );
        assert_eq!(
            addresses("see [Draft](http://localhost:5312/a) now"),
            vec![at(5312, "http://localhost:5312/a", Some("Draft"))]
        );
    }

    #[test]
    fn lks2_an_address_without_a_port_or_off_this_mac_is_not_named() {
        assert!(
            addresses("http://localhost/ https://example.com:3000 http://192.168.1.2:80 http://localhost:0 http://localhost:99999")
                .is_empty()
        );
    }

    #[test]
    fn lks2_only_assistant_text_blocks_are_read_and_the_offset_moves_on() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("record.jsonl");
        let lines = [
            r#"{"type":"user","message":{"content":"my http://localhost:1111"}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"at http://localhost:3000/x"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","input":{"text":"http://localhost:2222"}},{"type":"text","text":"up at http://localhost:5312"}]}}"#,
        ];
        std::fs::write(&path, format!("{}\n", lines.join("\n"))).unwrap();
        let (text, next) = assistant_text(&path, 0);
        assert_eq!(
            addresses(&text),
            vec![at(5312, "http://localhost:5312", None)]
        );
        assert_eq!(assistant_text(&path, next), (String::new(), next));
    }
}
