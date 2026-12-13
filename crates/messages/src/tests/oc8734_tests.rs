use super::*;
use crate::inbox::tests::{BatchRail, pending};

#[tokio::test]
async fn oc8734a_a_write_moves_the_revision_and_a_read_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let env = Env {
        touches: Arc::new(Touches::in_memory().unwrap()),
        clock: Arc::new(|| 100_000),
        fault: Arc::new(|_| Ok(())),
    };
    let messages =
        Messages::open_with(dir.path(), Bus::new(), Arc::new(BatchRail::default()), env).unwrap();
    let start = messages.revision().unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    messages
        .call(&ctx, "message.list", json!({}))
        .await
        .unwrap();
    assert_eq!(messages.revision(), Some(start));
    pending(&messages, &Actor::daemon(), "first");
    let written = messages.revision().unwrap();
    assert_ne!(written, start);
    messages
        .call(&ctx, "message.list", json!({}))
        .await
        .unwrap();
    assert_eq!(messages.revision(), Some(written));
}
