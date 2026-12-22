use std::sync::Arc;
use std::time::Duration;

use rpc::{RpcError, code};

use crate::common::{Fixture, star, until_file};
use crate::steer::{BOUND, RECORD, frozen, idle, read, start, steer, typed};

#[tokio::test]
async fn na11639b_every_not_accepted_reply_names_whether_it_was_typed() {
    let f = Arc::new(frozen(Fixture::running_without_inbox(RECORD), BOUND));
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    start(&f, &node.id).await;
    let refused = f
        .agents
        .coordinate(&node.id, "hello".to_owned())
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("nothing was typed"),
        "{refused}"
    );
    assert_eq!(read(&typed(&f)), "");

    let refused = |f: Arc<Fixture>, id: String| async move {
        let err = steer(&f, &id, "hello").await.unwrap().unwrap_err();
        assert_eq!(err.code, code::NOT_ACCEPTED);
        err.message
    };

    let (f, id) = idle(BOUND).await;
    tokio::time::pause();
    tokio::time::advance(agents::START_DOOR_ACK_BOUND + Duration::from_secs(1)).await;
    let message = refused(f, id).await;
    assert!(message.contains("nothing was typed"), "{message}");
    tokio::time::resume();

    for (effect, sentence) in [
        (
            RpcError::internal("the Terminal refused the write"),
            "nothing was typed",
        ),
        (
            RpcError::unknown_outcome("Steer bytes may have been written"),
            "the text was typed and may still be submitted",
        ),
    ] {
        let mut f = frozen(Fixture::running(RECORD), BOUND);
        f.agents = f.agents.with_steer_effect(move |_| Err(effect.clone()));
        let f = Arc::new(f);
        let node = f.spawn(None, None).await.unwrap();
        until_file(&f.dir.path().join("ready")).await;
        star(f.dir.path());
        start(&f, &node.id).await;
        let message = refused(f, node.base.id.clone()).await;
        assert!(message.contains(sentence), "{message}");
    }

    let (f, id) = idle(BOUND).await;
    let message = refused(f, id).await;
    assert!(
        message.contains("the text was typed and may still be submitted"),
        "{message}"
    );
}
