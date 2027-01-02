use super::*;
use crate::inbox::tests::{pending, pending_as, setup};
use contracts::agent::DigestEntry;

#[tokio::test(start_paused = true)]
async fn b5640e_quiet_work_rides_one_idle_batch() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    let entry = DigestEntry {
        name: "child".into(),
        kind: Kind::Working,
        earlier: Vec::new(),
        answered: false,
        last: "unchanged".into(),
        todos: 2,
        link: None,
        pads: vec![],
    };
    let body = crate::digest::push_body(&entry);
    let payload = crate::pushes::Payload::Digest {
        entries: vec![entry],
        stands_for: 1,
        as_of: Vec::new(),
    };
    let history = lock(&messages.inner.store)
        .insert(
            &Actor::daemon(),
            "m",
            MessageKind::Note,
            &body,
            None,
            MessageStatus::Delivered,
            None,
            0,
            (1, 1),
            &payload,
        )
        .unwrap();
    let quiet = pending_as(&messages, &Actor::daemon(), &body, &payload);
    on_idle(&messages.inner, "m", (1, 2), Pick::Next)
        .await
        .unwrap();
    assert!(lock(&inbox.batches).is_empty());
    assert!(!lock(&messages.inner.store).in_flight(quiet.id).unwrap());
    let ordinary = pending(&messages, &Actor::user(), "please continue");
    on_idle(&messages.inner, "m", (1, 2), Pick::Next)
        .await
        .unwrap();
    {
        let batches = lock(&inbox.batches);
        assert_eq!(batches.len(), 1);
        assert_eq!(
            batches[0].iter().map(|e| e.0).collect::<Vec<_>>(),
            [quiet.id, ordinary.id]
        );
    }
    for id in [quiet.id, ordinary.id] {
        let store = lock(&messages.inner.store);
        assert!(store.in_flight(id).unwrap());
        assert_eq!(
            store.get(id).unwrap().unwrap().status,
            MessageStatus::Pending
        );
    }
    on_idle(&messages.inner, "m", (1, 2), Pick::Next)
        .await
        .unwrap();
    assert_eq!(lock(&inbox.batches).len(), 1);
    messages.confirm_inbox("m", &[quiet.id, ordinary.id]);
    for id in [history.id, quiet.id, ordinary.id] {
        assert_eq!(
            lock(&messages.inner.store).get(id).unwrap().unwrap().status,
            MessageStatus::Delivered
        );
    }
    on_idle(&messages.inner, "m", (1, 2), Pick::Next)
        .await
        .unwrap();
    assert_eq!(lock(&inbox.batches).len(), 1);
}

#[tokio::test(start_paused = true)]
async fn dtc7a_every_door_turn_start_releases_the_kept_back_note() {
    crate::test_log::log_to_stderr();
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, _) = setup(dir.path());
    let inner = &messages.inner;
    let received = pending(&messages, &Actor::user(), "typed").id;
    for (case, attempt, revision, typed) in [
        ("working after a late receipt", "1", "3", true),
        ("working with nothing received", "1", "4", false),
        ("working in a later attempt", "2", "1", false),
    ] {
        if typed {
            crate::failure::typed_unreceipted(inner, "m", (1, 2), &[received]);
        }
        lock(&inner.kept_back).hold("m", "kid", 0);
        crate::test_log::take();
        on_status(inner, "m", attempt, revision, Kind::Working).await;
        assert_eq!(lock(&inner.kept_back).kept("m"), 1, "{case}");
        on_idle(inner, "m", (1, 2), Pick::Next).await.unwrap();
        assert_eq!(lock(&inner.kept_back).kept("m"), 0, "{case}");
        let lines = crate::test_log::take();
        let released: Vec<_> = lines
            .iter()
            .filter(|l| l.contains("released farewell"))
            .collect();
        assert_eq!(released.len(), 1, "{case}: {lines:?}");
        assert!(released[0].contains("act=none"), "{case}: {released:?}");
        on_idle(inner, "m", (1, 2), Pick::Next).await.unwrap();
        assert!(crate::test_log::take().is_empty(), "{case}");
    }
}
