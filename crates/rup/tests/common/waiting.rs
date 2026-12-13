use crate::daemon::{aimock, rail_tree_within};

use contracts::Kind;

use std::time::Duration;

pub async fn until<T>(bound: Duration, what: &str, mut probe: impl FnMut() -> Option<T>) -> T {
    tokio::time::timeout(bound, async {
        loop {
            if let Some(found) = probe() {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {what}"))
}

pub async fn idle(bound: Duration, client: &rpc::Client, id: &str) {
    until_async(bound, &format!("{id} idle"), || async {
        rail_tree_within(bound, client)
            .await
            .into_iter()
            .find(|n| n.id == id)
            .and_then(|n| n.status().map(|s| s.kind == Kind::Idle))
            .unwrap_or(false)
            .then_some(())
    })
    .await;
}

pub async fn until_async<T>(
    bound: Duration,
    what: &str,
    mut probe: impl AsyncFnMut() -> Option<T>,
) -> T {
    tokio::time::timeout(bound, async {
        loop {
            if let Some(found) = probe().await {
                return found;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never: {what}"))
}

pub async fn received(bound: Duration, model: &aimock::Model, needle: &str) {
    until(bound, &format!("the model received {needle:?}"), || {
        model
            .journal()
            .iter()
            .any(|entry| {
                entry["body"]["__aimock_truncated"] == true
                    && entry["response"]["fixture"]["match"]["userMessage"]
                        .as_str()
                        .is_some_and(|t| t.contains(needle))
                    || entry["body"]["messages"]
                        .as_array()
                        .is_some_and(|messages| {
                            messages.iter().any(|m| {
                                m["role"] == "user"
                                    && m["content"].as_str().is_some_and(|t| t.contains(needle))
                            })
                        })
            })
            .then_some(())
    })
    .await;
}

pub async fn turn_done(
    bound: Duration,
    model: &aimock::Model,
    client: &rpc::Client,
    door: &str,
    needle: &str,
) {
    received(bound, model, needle).await;
    idle(bound, client, door).await;
}
