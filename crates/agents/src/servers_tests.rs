use super::*;
use crate::claude_code::servers::Named;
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
fn lks2_the_last_address_per_port_wins_and_survives_a_restart() {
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
