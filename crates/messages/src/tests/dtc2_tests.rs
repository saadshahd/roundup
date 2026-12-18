use super::*;

impl Pushes {
    async fn quiet(&self, entry: &DigestEntry) {
        self.messages
            .push_digest("top", &entry.name, entry, false)
            .await;
    }

    async fn send_to_door(&self, body: &str) {
        for node in self.rail.0.lock().unwrap().iter_mut() {
            if node.id == "top" {
                node.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Idle;
            }
        }
        self.call_as(
            Actor::user(),
            "message.send",
            json!({"to":"top","kind":"note","body":body}),
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn dtc2_a_status_flip_of_a_child_starts_no_door_turn() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    for n in 0..12 {
        h.quiet(&entry("d", n)).await;
    }
    h.at(120_000).await;
    assert!(h.all().await.is_empty());
}

#[tokio::test]
async fn dtc2_quiet_notes_ride_in_the_next_waking_batch() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.quiet(&entry("d", 1)).await;
    h.quiet(&entry("d", 2)).await;
    h.quiet(&entry("mid", 3)).await;
    assert!(h.all().await.is_empty());
    let mut ended = entry("c", 0);
    ended.kind = Kind::Done;
    h.push(&ended).await;
    let sent = h.standing().await;
    assert_eq!(
        sent.len(),
        1,
        "one write holds the waking note and the quiet ones"
    );
    assert_eq!(h.pl(&sent[0]).weight(), 4);
    let names: Vec<_> = h
        .pl(&sent[0])
        .entries()
        .iter()
        .map(|e| e.name.clone())
        .collect();
    assert_eq!(names.len(), 3);
    for name in ["d", "mid", "c"] {
        assert!(names.contains(&name.to_owned()), "{names:?}");
    }
    let d = h
        .pl(&sent[0])
        .entries()
        .iter()
        .find(|e| e.name == "d")
        .unwrap()
        .todos;
    assert_eq!(d, 2, "each child's entry is folded to its newest");
}

#[tokio::test]
async fn dtc2_a_quiet_note_rides_in_a_turn_the_users_message_starts() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.quiet(&entry("d", 5)).await;
    assert!(h.all().await.is_empty());
    h.send_to_door("hello").await;
    let sent = h.standing().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(h.pl(&sent[0]).entries()[0].todos, 5);
}

#[tokio::test]
async fn dtc2_a_restart_keeps_the_waiting_quiet_notes() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.quiet(&entry("d", 7)).await;
    let h = h.restarted();
    h.at(120_000).await;
    assert!(h.all().await.is_empty(), "still quiet after the restart");
    h.send_to_door("wake").await;
    let sent = h.standing().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(h.pl(&sent[0]).entries()[0].todos, 7);
}

#[tokio::test]
async fn dtc2_a_report_wakes_the_door_within_2s() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.quiet(&entry("d", 1)).await;
    h.messages
        .save_wake("top", &["c".to_owned()], false, &[], 0, None)
        .unwrap();
    h.clock.store(10_000, Ordering::SeqCst);
    let mut ended = entry("c", 0);
    ended.kind = Kind::Done;
    h.push(&ended).await;
    h.clock.store(11_999, Ordering::SeqCst);
    let sent = h.standing().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(h.pl(&sent[0]).weight(), 2);
}

#[tokio::test]
async fn dtc2_error_and_needs_you_still_wake_the_door_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    for (n, kind) in [Kind::Error, Kind::NeedsYou].into_iter().enumerate() {
        let mut attention = entry(&format!("c{n}"), 0);
        attention.kind = kind;
        h.push(&attention).await;
        assert_eq!(
            h.standing().await.len(),
            n + 1,
            "{kind:?} is written at once"
        );
    }
}

#[tokio::test]
async fn dtc2_a_quiet_note_rides_in_a_turn_the_users_prompt_starts() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.quiet(&entry("d", 3)).await;
    assert!(h.all().await.is_empty());
    pushes::release_quiet(&h.messages.inner, "top", true).await;
    let sent = h.standing().await;
    assert_eq!(sent.len(), 1);
    assert_eq!(h.pl(&sent[0]).entries()[0].todos, 3);
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.quiet(&entry("e", 1)).await;
    pushes::release_quiet(&h.messages.inner, "top", false).await;
    assert!(h.all().await.is_empty());
}

#[tokio::test]
async fn dtc7_a_digest_whose_children_all_work_starts_no_door_turn() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.refuse.store(true, Ordering::SeqCst);
    let mut ended = entry("c", 0);
    ended.kind = Kind::Done;
    h.push(&ended).await;
    h.quiet(&entry("c", 1)).await;
    h.quiet(&entry("d", 2)).await;
    h.refuse.store(false, Ordering::SeqCst);
    h.at(120_000).await;
    assert!(
        h.standing().await.is_empty(),
        "no write while every child works"
    );
    h.send_to_door("next").await;
    let sent = h.standing().await;
    assert_eq!(sent.len(), 1, "the waiting entries ride the next turn");
    assert_eq!(h.pl(&sent[0]).weight(), 3);
}

#[tokio::test]
async fn dtc7_an_ended_child_beside_working_ones_still_wakes_the_door() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.refuse.store(true, Ordering::SeqCst);
    let mut ended = entry("c", 0);
    ended.kind = Kind::Done;
    h.push(&ended).await;
    h.quiet(&entry("d", 1)).await;
    h.refuse.store(false, Ordering::SeqCst);
    h.at(120_000).await;
    assert_eq!(h.standing().await.len(), 1);
}
