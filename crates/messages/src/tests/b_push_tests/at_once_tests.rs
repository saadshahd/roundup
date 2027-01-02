use super::*;

#[tokio::test]
async fn dtc2a_a_note_at_once_carries_the_answers_that_waited() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    let said = |last: String, kind| DigestEntry {
        last,
        kind,
        answered: true,
        ..entry("c", 1)
    };
    let failed = said("exited 1".into(), Kind::Error);
    let ready = said("The outer part is ready.".into(), Kind::Idle);
    h.push_digest("top", "c", &ready, false).await;
    h.messages
        .note_attention("top", "c", &failed)
        .await
        .unwrap();
    let all = h.all().await;
    let lines = "\n  answer: The outer part is ready.\n  last: exited 1\n";
    assert!(all[0].body.contains(lines), "{}", all[0].body);

    for n in 0..60 {
        let long = said(format!("{n:03} {}", "x".repeat(100)), Kind::Idle);
        h.push_digest("top", "c", &long, false).await;
    }
    h.messages
        .note_attention("top", "c", &failed)
        .await
        .unwrap();
    let all = h.all().await;
    let [_, full, note] = all.as_slice() else {
        panic!("{all:?}");
    };
    assert!(note.body.contains("\n  last: exited 1\n"), "{}", note.body);
    assert!(note.body.ends_with(&format!("message_get #{}]", full.id)));
    assert!(full.body.contains("\n  answer: 000 "), "{}", full.body);
}

#[tokio::test]
async fn b21a_an_attention_note_to_an_ended_door_waits_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    let door_is = |kind, terminal: Option<&str>| {
        let mut nodes = h.rail.0.lock().unwrap();
        let door = nodes.iter_mut().find(|node| node.id == "top").unwrap();
        let door = door.door_mut().unwrap();
        door.status.as_mut().unwrap().kind = kind;
        door.terminal_id = terminal.map(str::to_owned);
    };
    h.on_rail("c");
    door_is(Kind::Error, None);
    h.messages
        .note_attention("top", "c", &entry("c", 2))
        .await
        .unwrap_err();
    door_is(Kind::Working, Some("terminal-top"));
    h.at(60_000).await;
    let standing = h.standing().await;
    assert_eq!(standing.len(), 1);
    assert!(standing[0].body.contains("open todos: 2"));
}
