use serde_json::{Value, json};

use super::{action, ext, with};

#[tokio::test]
async fn hu81_an_extension_without_the_daemon_permission_reads_the_project_folder() {
    let fx = with(|root| {
        ext(
            root,
            "pinger",
            &[],
            &action(
                "user.ping",
                "const pong = await $.daemon.ping(); throw new Error(JSON.stringify(pong));",
            ),
        );
        ext(
            root,
            "other",
            &[],
            &action("user.other", "await $.daemon.describe();"),
        );
    })
    .await;
    fx.listed(&["user.other", "user.ping"]).await;
    let mut user = fx.user().await;
    let own = user.call("daemon.ping", Value::Null).await["result"].clone();
    assert!(own["project"].is_string(), "{own}");
    let reply = user.call("action.run", json!({"name":"user.ping"})).await;
    let message = reply["error"]["message"].as_str().unwrap_or_default();
    let (_, body) = message.split_once("failed: ").unwrap_or_default();
    let pong: Value =
        serde_json::from_str(body).unwrap_or_else(|_| panic!("ping was refused: {reply}"));
    assert_eq!(pong["project"], own["project"], "{pong}");
    let reply = user.call("action.run", json!({"name":"user.other"})).await;
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("permission `daemon`"),
        "{reply}"
    );
}
