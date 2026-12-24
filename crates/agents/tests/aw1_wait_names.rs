#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use agents::waits;
use contracts::agent::WaitKind;

#[test]
fn aw1_each_wait_kind_is_named_as_the_table_says() {
    let wake = waits::wake(3, "alpha", 0, 10);
    assert_eq!(
        (
            wake.id.as_str(),
            wake.kind,
            wake.name.as_str(),
            wake.endable
        ),
        ("wake:3", WaitKind::Wake, "alpha", true)
    );
    assert_eq!(waits::wake(3, "alpha", 2, 10).name, "alpha +2");

    let ask = waits::ask(7, "beta", 20);
    assert_eq!(
        (ask.id.as_str(), ask.kind, ask.name.as_str(), ask.endable),
        ("ask:7", WaitKind::Ask, "beta", true)
    );

    let script = waits::shell(0, "bash scripts/build.sh --fast", 30);
    assert_eq!(
        (script.kind, script.name.as_str(), script.endable),
        (WaitKind::Shell, "build.sh", false)
    );
    assert_eq!(
        script.command.as_deref(),
        Some("bash scripts/build.sh --fast")
    );
    let plain = waits::shell(1, "sleep 60", 31);
    assert_eq!(plain.name, "shell");
    assert_eq!(plain.command.as_deref(), Some("sleep 60"));
    assert!(!plain.endable);

    assert!(waits::background_agents(0).is_none());
    let one = waits::background_agents(1).unwrap();
    assert_eq!(
        (one.kind, one.name.as_str(), one.endable),
        (WaitKind::BackgroundAgents, "1 background Agent", false)
    );
    assert_eq!(
        waits::background_agents(2).unwrap().name,
        "2 background Agents"
    );

    let todo = waits::todo_blocker(42);
    assert_eq!(
        (todo.kind, todo.name.as_str(), todo.endable),
        (WaitKind::TodoBlocker, "#42", false)
    );
}

#[test]
fn aw1_waits_are_listed_oldest_first() {
    let listed = waits::oldest_first(vec![
        waits::ask(2, "beta", 20),
        waits::todo_blocker(9),
        waits::wake(1, "alpha", 0, 10),
        waits::shell(0, "sleep 1", 15),
    ]);
    let ids: Vec<&str> = listed.iter().map(|wait| wait.id.as_str()).collect();
    assert_eq!(ids, ["wake:1", "shell:0", "ask:2", "todo:9"]);
}
