#![allow(clippy::disallowed_methods)]
use super::*;

async fn call(
    daemon: &Daemon,
    actor: Actor,
    method: &str,
    params: Value,
) -> Result<Value, RpcError> {
    let (events, _) = mpsc::unbounded_channel();
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor,
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    daemon.route_inner(&mut conn, method, params).await
}

async fn daemon_with_workstream() -> (Daemon, tempfile::TempDir, String) {
    let dir = tempfile::tempdir().unwrap();
    let daemon = test_daemon(dir.path()).unwrap();
    let home = call(
        &daemon,
        Actor::user(),
        "rail.createWorkstream",
        json!({"name": "Shared"}),
    )
    .await
    .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    (daemon, dir, home)
}

fn agent(id: &str) -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: id.into(),
        parent: None,
    }
}

fn test_conn() -> Conn {
    let (events, _) = mpsc::unbounded_channel();
    Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: Actor::user(),
        peer: None,
        peer_key: None,
        events,
        output: None,
    }
}

#[tokio::test]
async fn bd1_an_agent_reads_and_edits_a_workstreams_board() {
    let (daemon, _dir, home) = daemon_with_workstream().await;
    let board = call(&daemon, agent("a1"), "board.read", json!({"home": home}))
        .await
        .unwrap();
    assert_eq!(board["items"], json!([]));
    assert_eq!(board["revision"], 1);

    let edited = call(
        &daemon,
        agent("a1"),
        "board.edit",
        json!({"home": home, "expectedRevision": 1, "ops": [
            {"op": "add", "item": {"id": "s1", "owner": agent("a1"), "element": {"type": "rectangle", "x": 0.0, "y": 0.0, "width": 2.0, "height": 2.0}}}
        ]}),
    )
    .await
    .unwrap();
    assert_eq!(edited["revision"], 2);

    let board = call(&daemon, Actor::user(), "board.read", json!({"home": home}))
        .await
        .unwrap();
    let item = &board["items"].as_array().unwrap()[0];
    assert_eq!(
        item["owner"]["id"],
        json!("a1"),
        "the Daemon stamps the maker"
    );
    assert_eq!(item["element"]["type"], json!("rectangle"));
}

#[tokio::test]
async fn bd1_a_home_that_is_no_workstream_is_refused() {
    let (daemon, _dir, home) = daemon_with_workstream().await;
    let missing = call(
        &daemon,
        Actor::user(),
        "board.read",
        json!({"home": "r404"}),
    )
    .await;
    assert_eq!(missing.unwrap_err().code, code::NOT_FOUND);
    let agent_home = call(
        &daemon,
        Actor::user(),
        "board.edit",
        json!({"home": home, "expectedRevision": 1, "ops": []}),
    )
    .await;
    assert!(agent_home.is_ok());
}

#[tokio::test]
async fn bd1_presence_is_served_for_agents_and_the_user() {
    let (daemon, _dir, home) = daemon_with_workstream().await;
    call(
        &daemon,
        agent("a1"),
        "board.presence",
        json!({"home": home, "holding": ["s1"], "acting": "drawing"}),
    )
    .await
    .unwrap();
    call(
        &daemon,
        Actor::user(),
        "board.presence",
        json!({"home": home, "holding": ["s1"], "acting": "drawing"}),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn bd1_the_board_methods_are_declared() {
    let (daemon, _dir, _home) = daemon_with_workstream().await;
    let named = daemon.daemon_methods(&mut test_conn()).await.unwrap();
    for method in [
        "board.read",
        "board.edit",
        "board.presence",
        "board.readPresence",
    ] {
        assert!(named.contains(&method.to_owned()), "{method}");
    }
}

#[tokio::test]
async fn sb5_read_presence_serves_user_and_agent_presence_for_a_workstream() {
    let (daemon, _dir, home) = daemon_with_workstream().await;
    let missing = call(
        &daemon,
        Actor::user(),
        "board.readPresence",
        json!({"home": "r404"}),
    )
    .await;
    assert_eq!(missing.unwrap_err().code, code::NOT_FOUND);

    call(
        &daemon,
        Actor::user(),
        "board.presence",
        json!({"home": home, "holding": ["s1"], "acting": "drawing"}),
    )
    .await
    .unwrap();
    call(
        &daemon,
        agent("a1"),
        "board.edit",
        json!({"home": home, "expectedRevision": 1, "ops": [
            {"op": "add", "item": {"id": "s1", "owner": agent("a1"), "element": {"type": "rectangle", "x": 0.0, "y": 0.0, "width": 2.0, "height": 2.0}}}
        ]}),
    )
    .await
    .unwrap();

    let presence = call(
        &daemon,
        Actor::user(),
        "board.readPresence",
        json!({"home": home}),
    )
    .await
    .unwrap();
    let actors = presence["actors"].as_array().unwrap();
    assert_eq!(actors.len(), 2);
    assert_eq!(actors[0]["actor"], json!(agent("a1")));
    assert_eq!(actors[0]["holding"], json!([]));
    assert!(actors[0].get("acting").is_none());
    assert!(actors[0]["age_ms"].is_u64());
    assert_eq!(actors[1]["actor"], json!(Actor::user()));
    assert_eq!(actors[1]["holding"], json!(["s1"]));
    assert_eq!(actors[1]["acting"], json!("drawing"));
    assert!(actors[1]["age_ms"].is_u64());
}

#[tokio::test]
async fn bd4a_an_agent_reads_its_own_workstreams_board_without_a_home() {
    let (daemon, _dir, home) = daemon_with_workstream().await;
    let named = call(&daemon, agent(&home), "board.read", json!({"home": home}))
        .await
        .unwrap();
    let bare = call(&daemon, agent(&home), "board.read", json!({}))
        .await
        .unwrap();
    assert_eq!(bare, named);
    assert_eq!(bare["revision"], 1);

    let missing = call(&daemon, agent(&home), "board.read", json!({"home": "nope"}))
        .await
        .unwrap_err();
    assert_eq!(missing.code, code::NOT_FOUND);
}

#[tokio::test]
async fn bd4c_a_read_with_no_home_and_no_workstream_names_home() {
    let (daemon, _dir, _home) = daemon_with_workstream().await;
    for actor in [Actor::user(), agent("stray")] {
        let err = call(&daemon, actor, "board.read", json!({}))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(
            err.message.contains("`home` names the Workstream"),
            "{}",
            err.message
        );
    }
}

#[tokio::test]
async fn bd4d_edit_still_requires_a_home() {
    let (daemon, _dir, home) = daemon_with_workstream().await;
    for method in ["board.edit", "board.presence"] {
        let err = call(
            &daemon,
            agent(&home),
            method,
            json!({"expectedRevision": 1, "ops": []}),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS, "{method}");
    }
}

#[tokio::test]
async fn bd5a_a_delete_in_the_add_shape_names_its_position_and_field() {
    let (daemon, _dir, home) = daemon_with_workstream().await;
    let item = json!({"id": "s1", "element": {"id": "s1", "type": "rectangle", "x": 0, "y": 0}});
    let before = call(&daemon, Actor::user(), "board.read", json!({"home": home}))
        .await
        .unwrap();
    let err = call(
        &daemon,
        Actor::user(),
        "board.edit",
        json!({"home": home, "expectedRevision": before["revision"], "ops": [
            {"op": "add", "item": item},
            {"op": "delete", "item": {"id": "s1"}},
        ]}),
    )
    .await
    .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for want in [
        "ops[1]",
        "(delete)",
        "missing field id",
        "unknown field item",
        r#"{"op":"delete","id":"w1"}"#,
    ] {
        assert!(err.message.contains(want), "{want}: {}", err.message);
    }
    let after = call(&daemon, Actor::user(), "board.read", json!({"home": home}))
        .await
        .unwrap();
    assert_eq!(after, before);
}
