use super::*;
use crate::inbox::tests::pending;
use crate::store::ReceiverState;

fn gone(messages: &Messages, count: usize) {
    let store = lock(&messages.inner.store);
    for i in 0..count {
        store
            .set_generation(
                &format!("gone-{i}"),
                ReceiverState {
                    attempt: 1,
                    revision: i64::MAX,
                    closed_revision: i64::MAX,
                    closed: true,
                },
            )
            .unwrap();
    }
}

#[tokio::test]
async fn oc11664a_a_rail_change_costs_the_same_with_a_thousand_gone_receivers() {
    let counts = statements_by_history([0, 1_000], gone, |inner| async move {
        crate::delivery::resync(&inner).await;
    })
    .await;
    assert_eq!(counts[0], counts[1]);
}

#[tokio::test]
async fn oc11664b_a_receiver_missing_from_the_rail_is_still_ended() {
    let dir = tempfile::tempdir().unwrap();
    let rail = Arc::new(crate::inbox::tests::BatchRail::default());
    let messages = Messages::open(dir.path(), Bus::new(), rail).unwrap();
    gone(&messages, 3);
    pending(&messages, &Actor::daemon(), "left");
    lock(&messages.inner.store)
        .set_generation(
            "m",
            ReceiverState {
                attempt: 1,
                revision: 2,
                closed_revision: -1,
                closed: false,
            },
        )
        .unwrap();
    assert!(crate::delivery::resync(&messages.inner).await);
    let store = lock(&messages.inner.store);
    let state = store.generation("m").unwrap().unwrap();
    assert!(state.closed);
    assert_eq!(state.closed_revision, i64::MAX);
    assert!(store.list_pending_to("m").unwrap().is_empty());
    assert_eq!(store.generation("gone-0").unwrap().unwrap().attempt, 1);
}
