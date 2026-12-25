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

    fn line(text: &str) -> String {
        format!(
            "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}\n"
        )
    }

    fn named(dir: &Path, text: &str) -> crate::servers::Servers {
        std::fs::create_dir_all(dir.join("agents")).unwrap();
        let path = dir.join("record.jsonl");
        std::fs::write(&path, line(text)).unwrap();
        let servers = crate::servers::Servers::default();
        servers.read_turn(dir, "00000001-aaaa", path);
        servers
    }

    fn urls(servers: &crate::servers::Servers) -> Vec<(String, Option<String>)> {
        servers
            .list("00000001-aaaa")
            .servers
            .into_iter()
            .map(|s| (s.url, s.name))
            .collect()
    }

    fn reading(pid: u32, agent: &str) -> crate::guard::Reading {
        crate::guard::Reading {
            pid,
            start: 1,
            agent: Some(agent.to_owned()),
            memory: 0,
            name: "node".into(),
            protected: false,
        }
    }

    fn guard(
        wanted: std::collections::HashMap<String, std::collections::HashSet<u16>>,
    ) -> (
        crate::guard::Live,
        std::sync::Arc<
            std::sync::Mutex<
                Vec<std::collections::HashMap<String, std::collections::HashSet<u16>>>,
            >,
        >,
        std::sync::Arc<std::sync::atomic::AtomicUsize>,
    ) {
        let reports = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let asked = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (sink, count) = (
            std::sync::Arc::clone(&reports),
            std::sync::Arc::clone(&asked),
        );
        let live = crate::guard::Live::new(
            Vec::new(),
            None,
            Default::default,
            Default::default,
            Default::default,
            Default::default(),
            std::time::Duration::from_secs(600),
        )
        .with_servers(
            move || {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                wanted.clone()
            },
            move |ports| sink.lock().unwrap().push(ports),
        );
        (live, reports, asked)
    }

    #[test]
    fn lks3_a_restart_keeps_the_named_addresses_and_reads_only_after_the_stored_offset() {
        let dir = tempfile::tempdir().unwrap();
        let first = named(dir.path(), "[Draft](http://localhost:5312/a)");
        drop(first);
        let path = dir.path().join("record.jsonl");
        let mut grown = std::fs::read(&path).unwrap();
        grown.extend(line("and http://localhost:3000").bytes());
        std::fs::write(&path, grown).unwrap();
        let restarted = crate::servers::Servers::default();
        assert!(restarted.read_turn(dir.path(), "00000001-aaaa", path.clone()));
        assert!(!restarted.read_turn(dir.path(), "00000001-aaaa", path));
        assert_eq!(
            restarted.wanted(dir.path())["00000001-aaaa"],
            std::collections::HashSet::from([5312, 3000])
        );
    }

    #[test]
    fn lks2_a_listening_port_names_only_the_pids_asked_about() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let me = std::process::id();
        let wanted = std::collections::HashMap::from([
            ("a".to_owned(), std::collections::HashSet::from([port])),
            ("c".to_owned(), std::collections::HashSet::from([port])),
        ]);
        let (mut live, reports, _) = guard(wanted);
        live.read_servers(&[
            reading(me, "a"),
            reading(u32::MAX - 1, "c"),
            reading(me, "b"),
        ]);
        let seen = reports.lock().unwrap().pop().unwrap();
        assert_eq!(seen["a"], std::collections::HashSet::from([port]));
        assert!(seen["c"].is_empty());
        assert!(!seen.contains_key("b"));
    }

    #[test]
    fn lks6_a_stopped_listener_leaves_the_next_read() {
        let dir = tempfile::tempdir().unwrap();
        let servers = named(dir.path(), "[Draft](http://localhost:5312/a)");
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let me = std::process::id();
        let wanted = std::collections::HashMap::from([(
            "00000001-aaaa".to_owned(),
            std::collections::HashSet::from([port, 5312]),
        )]);
        let (mut live, reports, _) = guard(wanted);
        live.read_servers(&[reading(me, "00000001-aaaa")]);
        assert!(reports.lock().unwrap().pop().unwrap()["00000001-aaaa"].contains(&port));
        drop(listener);
        live.read_servers(&[reading(me, "00000001-aaaa")]);
        let after = reports.lock().unwrap().pop().unwrap();
        assert!(after["00000001-aaaa"].is_empty());
        *crate::servers::lock(&servers.listening) = after;
        assert!(urls(&servers).is_empty());
    }

    #[test]
    fn lks6_a_server_shows_only_while_its_named_port_is_listening_and_agents_naming_nothing_are_not_read()
     {
        let dir = tempfile::tempdir().unwrap();
        let servers = named(
            dir.path(),
            "[Draft](http://localhost:5312/a) and http://127.0.0.1:3000",
        );
        assert!(!servers.wanted(dir.path()).contains_key("00000002-bbbb"));
        assert!(urls(&servers).is_empty());
        let listening = |ports: &[u16]| {
            crate::servers::lock(&servers.listening)
                .insert("00000001-aaaa".into(), ports.iter().copied().collect());
        };
        listening(&[5312, 9999]);
        assert_eq!(
            urls(&servers),
            vec![(
                "http://localhost:5312/a".to_owned(),
                Some("Draft".to_owned())
            )]
        );
        listening(&[]);
        assert!(urls(&servers).is_empty());

        let (mut live, reports, asked) = guard(Default::default());
        live.read_servers(&[reading(std::process::id(), "00000002-bbbb")]);
        assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(reports.lock().unwrap().is_empty());
    }
}
