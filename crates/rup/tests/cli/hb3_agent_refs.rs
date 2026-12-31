use super::*;

#[tokio::test]
async fn hb3_todo_assign_takes_a_positional_agent_ref() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("hb3.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let run = on(&socket);
    let positional = run.rup(&["todo", "assign", "812", "713"]).await;
    assert_eq!(code(&positional), 0, "{}", err(&positional));
    assert_eq!(
        request_of(&mut seen, "todo.assign").await,
        json!({"id": "812", "owner": "713"})
    );
    let both = run
        .rup(&["todo", "assign", "812", "713", "--owner", "714"])
        .await;
    assert_eq!(code(&both), 2);
    let help = out(&run.rup(&["help", "todo", "assign"]).await);
    assert!(help.contains("<agent>"), "{help}");
}

#[tokio::test]
async fn hb3_owner_flag_takes_a_bare_agent_ref() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    let unknown = run
        .rup(&["todo", "assign", "1", "--owner", "no-such-agent"])
        .await;
    assert_ne!(code(&unknown), 0);
    assert!(err(&unknown).contains("no-such-agent"), "{}", err(&unknown));
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("owner.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    on(&socket)
        .rup(&["todo", "assign", "812", "--owner", "713"])
        .await;
    assert_eq!(request_of(&mut seen, "todo.assign").await["owner"], "713");
}

#[tokio::test]
async fn hb3_terminal_read_from_names_after() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("from.sock");
    let mut seen = stand_in(
        &socket,
        false,
        vec![("terminal.read", terminal_reply())],
        &[],
    );
    let run = on(&socket);
    let output = run.rup(&["terminal", "read", "3", "--from", "120"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        request_of(&mut seen, "terminal.read").await,
        json!({"id": "3", "after": 120, "reader": "a1"})
    );
    let help = out(&run.rup(&["help", "terminal", "read"]).await);
    assert!(help.contains("--from"), "{help}");
}
