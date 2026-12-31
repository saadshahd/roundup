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
        orphan: false,
    }
}

type Ports = std::collections::HashMap<String, std::collections::HashSet<u16>>;
type Reports = std::sync::Arc<std::sync::Mutex<Vec<Ports>>>;
type Asked = std::sync::Arc<std::sync::atomic::AtomicUsize>;

fn guard(wanted: Ports) -> (crate::guard::Live, Reports, Asked) {
    let reports = Reports::default();
    let asked = Asked::default();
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

fn only(agent: &str, ports: &[u16]) -> Ports {
    Ports::from([(agent.to_owned(), ports.iter().copied().collect())])
}

fn last(reports: &Reports) -> Ports {
    reports.lock().unwrap().pop().unwrap()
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

#[test]
fn lks2_a_port_owned_by_another_agent_or_program_shows_nothing() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (mut live, reports, _) = guard(only("a", &[port]));
    live.read_servers(&[reading(std::process::id(), "b")]);
    assert!(last(&reports)["a"].is_empty());
    live.read_servers(&[reading(u32::MAX - 1, "a")]);
    assert!(last(&reports)["a"].is_empty());
}

#[test]
fn lks2_a_detached_process_and_a_tunnel_of_the_agent_count() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (mut live, reports, _) = guard(only("a", &[port]));
    live.read_servers(&[reading(u32::MAX - 1, "a"), reading(std::process::id(), "a")]);
    assert_eq!(last(&reports)["a"], std::collections::HashSet::from([port]));
}

#[test]
fn lks3_a_process_exit_removes_the_link_within_a_second() {
    let dir = tempfile::tempdir().unwrap();
    let servers = named(dir.path(), "[Draft](http://localhost:5312/a)");
    let (mut live, reports, _) = guard(only("00000001-aaaa", &[5312]));
    live.read_servers(&[]);
    let after = last(&reports);
    assert!(after["00000001-aaaa"].is_empty());
    *crate::servers::lock(&servers.listening) = after;
    assert!(urls(&servers).is_empty());
}

#[test]
fn lks3_a_closed_port_leaves_at_the_next_guard_read() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let me = [reading(std::process::id(), "a")];
    let (mut live, reports, _) = guard(only("a", &[port]));
    live.read_servers(&me);
    assert_eq!(last(&reports)["a"], std::collections::HashSet::from([port]));
    drop(listener);
    live.read_servers(&me);
    assert!(last(&reports)["a"].is_empty());
}

#[test]
fn lks3_a_server_listening_again_returns_without_a_reply() {
    let dir = tempfile::tempdir().unwrap();
    let servers = named(dir.path(), "[Draft](http://localhost:5312/a)");
    let path = dir.path().join("record.jsonl");
    let show = |ports: &[u16]| {
        crate::servers::lock(&servers.listening)
            .insert("00000001-aaaa".into(), ports.iter().copied().collect());
        urls(&servers).len()
    };
    assert_eq!(show(&[5312]), 1);
    assert_eq!(show(&[]), 0);
    assert_eq!(show(&[5312]), 1);
    assert!(!servers.read_turn(dir.path(), "00000001-aaaa", path));
}

#[test]
fn lks3_an_unchanged_list_emits_no_event() {
    let (dir, bus, shared) = crate::store::tests::shared_over_temp_dir(std::sync::Arc::new(|| 0));
    let mut events = bus.subscribe();
    std::fs::create_dir_all(dir.path().join("agents")).unwrap();
    let path = dir.path().join("record.jsonl");
    std::fs::write(&path, line("http://localhost:5312")).unwrap();
    shared
        .events
        .servers
        .read_turn(dir.path(), "00000001-aaaa", path);
    let set = |ports: &[u16]| {
        crate::servers::lock(&shared.events.servers.listening)
            .insert("00000001-aaaa".into(), ports.iter().copied().collect());
        shared.publish_servers("00000001-aaaa");
    };
    set(&[5312]);
    assert!(events.try_recv().is_ok());
    set(&[5312, 9999]);
    assert!(events.try_recv().is_err());
    set(&[]);
    assert!(events.try_recv().is_ok());
}

#[test]
fn lks3_a_real_listener_stopped_leaves_and_started_returns() {
    let first = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = first.local_addr().unwrap().port();
    let me = [reading(std::process::id(), "a")];
    let (mut live, reports, _) = guard(only("a", &[port]));
    live.read_servers(&me);
    assert!(last(&reports)["a"].contains(&port));
    drop(first);
    live.read_servers(&me);
    assert!(last(&reports)["a"].is_empty());
    let _again = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    live.read_servers(&me);
    assert!(last(&reports)["a"].contains(&port));
}

#[test]
fn lks6_a_turn_stop_makes_no_model_call_for_links() {
    let dir = tempfile::tempdir().unwrap();
    let servers = named(dir.path(), "[Draft](http://localhost:5312/a)");
    assert!(servers.wanted(dir.path()).contains_key("00000001-aaaa"));
    let mut files: Vec<_> = std::fs::read_dir(dir.path().join("agents"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, vec!["00000001-aaaa.servers.json".to_owned()]);
    assert!(!dir.path().join("links.log").exists());
}

#[test]
fn lks6_an_agent_with_no_named_address_causes_no_port_read() {
    let (mut live, reports, asked) = guard(Ports::default());
    live.read_servers(&[reading(std::process::id(), "a")]);
    assert_eq!(asked.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert!(reports.lock().unwrap().is_empty());
}

#[test]
fn lks6_only_the_named_agents_own_processes_are_read() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let (mut live, reports, _) = guard(only("a", &[port]));
    live.read_servers(&[reading(std::process::id(), "b"), reading(u32::MAX - 1, "a")]);
    let seen = last(&reports);
    assert!(seen["a"].is_empty());
    assert!(!seen.contains_key("b"));
}
