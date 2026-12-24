use super::*;
use crate::claude_code::servers::Named;
use crate::guard::{self, Reading};
use contracts::links::LiveServer;
use std::collections::{BTreeSet, HashMap, HashSet};

fn named(port: u16, url: &str) -> Named {
    Named {
        port,
        url: url.into(),
        name: None,
    }
}

fn live(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| (*id).to_owned()).collect()
}

#[test]
fn lks2_the_last_address_per_port_is_kept_with_path_and_query() {
    let dir = tempfile::tempdir().unwrap();
    let servers = Servers::default();
    servers.name(
        dir.path(),
        "a1",
        vec![
            named(3000, "http://localhost:3000/old"),
            named(4000, "http://localhost:4000"),
        ],
    );
    servers.name(
        dir.path(),
        "a1",
        vec![named(3000, "http://localhost:3000/new?x=1")],
    );
    let listed = servers.listed("a1", &BTreeSet::from([3000, 4000, 5000]));
    let urls: Vec<&str> = listed.iter().map(|s| s.url.as_str()).collect();
    assert_eq!(
        urls,
        ["http://localhost:4000", "http://localhost:3000/new?x=1"]
    );
}

#[test]
fn lks2_named_addresses_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let servers = Servers::default();
    servers.name(
        dir.path(),
        "a1",
        vec![
            named(3000, "http://localhost:3000"),
            named(4000, "http://localhost:4000"),
        ],
    );
    let restarted = Servers::default();
    assert_eq!(
        restarted.ports(dir.path(), &live(&["a1", "a2"])),
        HashMap::from([("a1".to_owned(), HashSet::from([3000, 4000]))])
    );
    assert!(restarted.ports(dir.path(), &live(&["a2"])).is_empty());

    restarted.forget(dir.path(), "a1");
    assert!(
        Servers::default()
            .ports(dir.path(), &live(&["a1"]))
            .is_empty()
    );
}

#[test]
fn lks3_a_name_wakes_the_guard_only_when_the_named_addresses_change() {
    let dir = tempfile::tempdir().unwrap();
    let servers = Servers::default();
    let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = std::sync::Arc::clone(&woken);
    assert!(
        servers
            .woken
            .set(Box::new(move || {
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }))
            .is_ok()
    );
    for _ in 0..2 {
        servers.name(dir.path(), "a1", vec![named(3000, "http://localhost:3000")]);
    }
    servers.name(dir.path(), "a1", Vec::new());
    assert_eq!(woken.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn lks3_a_list_is_shown_only_when_it_changes() {
    let servers = Servers::default();
    let one = vec![LiveServer {
        url: "http://localhost:3000".into(),
        name: None,
    }];
    assert!(!servers.show("a1", Vec::new()));
    assert!(servers.show("a1", one.clone()));
    assert!(!servers.show("a1", one.clone()));
    assert_eq!(servers.shown("a1"), one);
    assert!(servers.show("a1", Vec::new()));
    assert!(servers.shown("a1").is_empty());
}

fn reading(pid: u32, agent: Option<&str>, name: &str) -> Reading {
    Reading {
        pid,
        start: 1,
        agent: agent.map(str::to_owned),
        memory: 0,
        name: name.into(),
        protected: false,
    }
}

fn wanting(agent: &str, ports: &[u16]) -> HashMap<String, HashSet<u16>> {
    HashMap::from([(agent.to_owned(), ports.iter().copied().collect())])
}

fn ports(list: &[u16]) -> BTreeSet<u16> {
    list.iter().copied().collect()
}

#[test]
fn lks2_a_port_held_by_another_agent_or_program_shows_nothing() {
    let readings = [
        reading(10, Some("a1"), "node"),
        reading(20, Some("a2"), "node"),
        reading(30, None, "postgres"),
    ];
    let found = guard::listening(&readings, &wanting("a1", &[3000]), |_| {
        vec![(20, 3000), (30, 3000), (10, 9999)]
    });
    assert!(found.is_empty());
}

#[test]
fn lks2_a_detached_process_and_a_tunnel_of_the_agent_count() {
    let readings = [
        reading(11, Some("a1"), "node"),
        reading(12, Some("a1"), "ssh"),
    ];
    let found = guard::listening(&readings, &wanting("a1", &[3000, 4000]), |_| {
        vec![(11, 3000), (12, 4000)]
    });
    assert_eq!(
        found,
        HashMap::from([("a1".to_owned(), ports(&[3000, 4000]))])
    );
}

#[test]
fn lks3_a_process_exit_removes_the_link_within_a_second() {
    let named = wanting("a1", &[3000]);
    let mut last = HashMap::new();
    let up = guard::listening(&[reading(10, Some("a1"), "node")], &named, |_| {
        vec![(10, 3000)]
    });
    assert_eq!(
        guard::changed(&mut last, up),
        [("a1".to_owned(), ports(&[3000]))]
    );
    let gone = guard::listening(&[], &named, |_| unreachable!("no process, no read"));
    assert_eq!(
        guard::changed(&mut last, gone),
        [("a1".to_owned(), ports(&[]))]
    );
}

#[test]
fn lks3_a_closed_port_leaves_at_the_next_guard_read() {
    let named = wanting("a1", &[3000]);
    let readings = [reading(10, Some("a1"), "node")];
    let mut last = HashMap::new();
    guard::changed(
        &mut last,
        guard::listening(&readings, &named, |_| vec![(10, 3000)]),
    );
    let closed = guard::listening(&readings, &named, |_| Vec::new());
    assert_eq!(
        guard::changed(&mut last, closed),
        [("a1".to_owned(), ports(&[]))]
    );
}

#[test]
fn lks3_a_server_listening_again_returns_without_a_reply() {
    let dir = tempfile::tempdir().unwrap();
    let servers = Servers::default();
    servers.name(dir.path(), "a1", vec![named(3000, "http://localhost:3000")]);
    let named_ports = wanting("a1", &[3000]);
    let readings = [reading(10, Some("a1"), "node")];
    let mut last = HashMap::new();
    for open in [true, false, true] {
        let now = guard::listening(&readings, &named_ports, |_| {
            if open { vec![(10, 3000)] } else { Vec::new() }
        });
        for (agent, listening) in guard::changed(&mut last, now) {
            servers.show(&agent, servers.listed(&agent, &listening));
        }
        assert_eq!(servers.shown("a1").len(), usize::from(open));
    }
}

#[test]
fn lks3_an_unchanged_list_emits_no_event() {
    let named = wanting("a1", &[3000]);
    let readings = [reading(10, Some("a1"), "node")];
    let mut last = HashMap::new();
    let read = || guard::listening(&readings, &named, |_| vec![(10, 3000)]);
    assert_eq!(guard::changed(&mut last, read()).len(), 1);
    assert!(guard::changed(&mut last, read()).is_empty());
}

#[test]
fn lks3_a_real_listener_stopped_leaves_and_started_returns() {
    let dir = tempfile::tempdir().unwrap();
    let servers = Servers::default();
    let me = std::process::id();
    let readings = [reading(me, Some("a1"), "test")];
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    servers.name(
        dir.path(),
        "a1",
        addresses(&format!("Running at http://localhost:{port}/app")),
    );
    let named_ports = servers.ports(dir.path(), &live(&["a1"]));
    let read = || guard::listening(&readings, &named_ports, guard::sockets::listening);
    let shown = |found: HashMap<String, BTreeSet<u16>>| {
        servers.listed("a1", found.get("a1").unwrap_or(&BTreeSet::new()))
    };
    let urls = [format!("http://localhost:{port}/app")];
    assert_eq!(
        shown(read()).iter().map(|s| &s.url).collect::<Vec<_>>(),
        urls.iter().collect::<Vec<_>>()
    );
    drop(listener);
    assert!(shown(read()).is_empty());
    let _again = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
    assert_eq!(shown(read()).len(), 1);
}

#[test]
fn lks6_an_agent_with_no_named_address_causes_no_port_read() {
    let readings = [
        reading(10, Some("a1"), "node"),
        reading(20, Some("a2"), "node"),
    ];
    let found = guard::listening(&readings, &HashMap::new(), |_| {
        panic!("no address named, no socket read")
    });
    assert!(found.is_empty());
}

#[test]
fn lks6_only_the_named_agents_own_processes_are_read() {
    let readings = [
        reading(10, Some("a1"), "node"),
        reading(11, Some("a1"), "ssh"),
        reading(20, Some("a2"), "node"),
        reading(30, None, "postgres"),
    ];
    let mut asked = Vec::new();
    guard::listening(&readings, &wanting("a1", &[3000]), |pids| {
        asked = pids.to_vec();
        Vec::new()
    });
    asked.sort_unstable();
    assert_eq!(asked, [10, 11]);
}

#[tokio::test]
async fn lks6_a_turn_stop_makes_no_model_call_for_links() {
    let fixture = crate::events::a7180_tests::fixture(Err("not asked"), None);
    let dir = fixture.shared.rail_view.data_dir.clone();
    let transcript = dir.join("record.jsonl");
    std::fs::write(
        &transcript,
        r#"{"type":"assistant","message":{"content":[{"type":"text","text":"All done. Running at http://localhost:4444/app"}]}}
"#,
    )
    .unwrap();
    fixture.signal(serde_json::json!({"hook_event_name":"UserPromptSubmit"}));
    fixture.signal(serde_json::json!({
        "hook_event_name":"Stop",
        "last_assistant_message":"All done. The PR is merged.",
        "transcript_path": transcript,
    }));
    let want = live(&[fixture.id.as_str()]);
    let servers = &fixture.shared.events.servers;
    while servers.ports(&dir, &want).is_empty() {
        tokio::task::yield_now().await;
    }
    assert_eq!(fixture.calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(!dir.join("links.log").exists());
}
