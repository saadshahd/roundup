use contracts::agent::EndedBy;
use serde_json::json;

use crate::common::Fixture;

#[tokio::test]
async fn rs8854_a_signalled_end_survives_restart() {
    let mut signalled = Fixture::running("kill -9 $$");
    let node = signalled.spawn(None, None).await.unwrap();
    crate::a8473e::end_of(&mut signalled, &node.id).await;
    let before = signalled.agents.run_end(&node.id).await.unwrap().unwrap();
    assert_eq!(before.ended_by, EndedBy::HostDied);

    let signalled = signalled.reopen();
    assert_eq!(
        signalled.agents.run_end(&node.id).await.unwrap(),
        Some(before)
    );

    let mut stopped = Fixture::running("sleep 30");
    let node = stopped.spawn(None, None).await.unwrap();
    stopped
        .call("agent.stop", json!({"id": node.id}))
        .await
        .unwrap();
    crate::a8473e::end_of(&mut stopped, &node.id).await;
    let stopped = stopped.reopen();
    let end = stopped.agents.run_end(&node.id).await.unwrap().unwrap();
    assert_eq!(end.ended_by, EndedBy::UserStop);
}
