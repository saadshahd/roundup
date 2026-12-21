use std::sync::Arc;
use std::time::Duration;

use contracts::Kind;

use crate::common::{Fixture, GATED, star, status_of, until_file};
use crate::steer::{BOUND, frozen, idle, paste, read, signal, start, typed, until_typed};

#[tokio::test]
async fn ax11230d_a_delivery_is_not_typed_into_a_prompt_the_user_is_typing() {
    let body = GATED.replace("exec cat", "printf '│ ❯ half a thought │\\n'; exec cat");
    let f = Arc::new(frozen(Fixture::running(&body), BOUND));
    let node = f.spawn(None, None).await.unwrap();
    until_file(&f.dir.path().join("ready")).await;
    star(f.dir.path());
    start(&f, &node.id).await;
    let id = node.base.id;
    let terminal = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == id)
        .and_then(|n| n.terminal_id())
        .unwrap();
    let screen = || f.terminals.read_screen(&terminal, None).unwrap().lines;
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    while !screen().iter().any(|line| line.contains("half a thought")) {
        tick.tick().await;
    }

    let refused = f.agents.prompt(&id, "from a delivery").await;

    assert!(matches!(refused, Err(agents::PromptError::Busy { .. })));
    assert_eq!(read(&typed(&f)), "");
}

#[tokio::test]
async fn ax11230d_two_deliveries_at_one_idle_are_separate_turns() {
    let (f, id) = idle(Duration::from_secs(30)).await;
    let first = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.agents.prompt(&id, "[from a]\none").await })
    };
    let one = paste("[from a]\none");
    assert_eq!(until_typed(&f, one.len()).await, one);

    let second = f.agents.prompt(&id, "[from b]\ntwo").await;
    assert!(matches!(second, Err(agents::PromptError::Busy { .. })));
    signal(&f, &id, "UserPromptSubmit").await;
    first.await.unwrap().unwrap();
    signal(&f, &id, "Stop").await;
    f.until(|tree| status_of(tree, &id).kind == Kind::Idle)
        .await;

    let next = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.agents.prompt(&id, "[from b]\ntwo").await })
    };
    let both = format!("{one}{}", paste("[from b]\ntwo"));
    assert_eq!(until_typed(&f, both.len()).await, both);
    signal(&f, &id, "UserPromptSubmit").await;
    next.await.unwrap().unwrap();
}
