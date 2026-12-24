use super::servers::{Named, addresses, assistant_text};

fn named(port: u16, url: &str, name: Option<&str>) -> Named {
    Named {
        port,
        url: url.into(),
        name: name.map(str::to_owned),
    }
}

#[test]
fn lks2_only_an_assistant_reply_naming_a_loopback_address_with_a_port_counts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("record.jsonl");
    let lines = [
        r#"{"type":"user","message":{"role":"user","content":"try http://localhost:1111"}}"#,
        r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"at http://localhost:2222/x"}]}}"#,
        r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","input":{"command":"open http://localhost:3333"}},{"type":"text","text":"Running at http://localhost:4444/app"}]}}"#,
    ];
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    let (text, end) = assistant_text(&path, 0);
    assert_eq!(
        addresses(&text),
        [named(4444, "http://localhost:4444/app", None)]
    );
    assert_eq!(end, std::fs::metadata(&path).unwrap().len());
}

#[test]
fn tr8929c_a_restart_reads_assistant_text_only_after_the_stored_offset() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("record.jsonl");
    let line = |text: &str| {
        format!(
            "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"{text}\"}}]}}}}\n"
        )
    };
    std::fs::write(&path, line("one")).unwrap();
    let (first, offset) = assistant_text(&path, 0);
    assert_eq!(first, "one\n");
    let mut grown = std::fs::read(&path).unwrap();
    grown.extend(line("two").bytes());
    grown.extend(b"{\"type\":\"assis");
    std::fs::write(&path, grown).unwrap();
    let (second, next) = assistant_text(&path, offset);
    assert_eq!(second, "two\n");
    assert_eq!(assistant_text(&path, next).0, "");
}

#[test]
fn lks2_the_name_is_the_markdown_link_text_or_the_port() {
    let text = "[Links strip draft](http://localhost:5312/a?b=1), then https://127.0.0.1:8443/. \
                Also (http://[::1]:3000/x). No port http://localhost/ nor localhost:3000, \
                nor http://example.com:3000 nor http://localhost.evil.com:3000 nor <http://localhost:9000>.";
    assert_eq!(
        addresses(text),
        [
            named(
                5312,
                "http://localhost:5312/a?b=1",
                Some("Links strip draft")
            ),
            named(8443, "https://127.0.0.1:8443/", None),
            named(3000, "http://[::1]:3000/x", None),
            named(9000, "http://localhost:9000", None),
        ]
    );
}
