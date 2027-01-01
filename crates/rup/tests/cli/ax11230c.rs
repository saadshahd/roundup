use super::*;

#[tokio::test]
async fn ax11230c_todo_assign_takes_a_positional_agent_ref() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let run = on(&socket);
    let output = run.rup(&["todo", "assign", "7", "worker"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        request_of(&mut seen, "todo.assign").await,
        json!({"id": "7", "owner": "worker"})
    );
    let output = run.rup(&["todo", "assign", "7", "--owner", "me"]).await;
    assert_eq!(code(&output), 0, "{}", err(&output));
    assert_eq!(
        request_of(&mut seen, "todo.assign").await,
        json!({"id": "7", "owner": "me"})
    );
}

#[tokio::test]
async fn ax11230c_owner_flag_takes_an_agent_ref_and_still_takes_json() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let run = on(&socket);
    run.rup(&["todo", "assign", "7", "--owner", "name:worker"])
        .await;
    assert_eq!(
        request_of(&mut seen, "todo.assign").await["owner"],
        "name:worker"
    );
    let actor = r#"{"kind":"agent","id":"4"}"#;
    run.rup(&["todo", "assign", "7", "--owner", actor]).await;
    assert_eq!(
        request_of(&mut seen, "todo.assign").await["owner"],
        json!({"kind": "agent", "id": "4"})
    );
}

#[tokio::test]
async fn ax11230c_an_unknown_owner_ref_exits_2_naming_the_forms() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let reply = match request["method"].as_str().unwrap() {
                        "todo.assign" => {
                            json!({"jsonrpc":"2.0","id":request["id"],"error":{"code":-32001,"message":"no Agent named nobody"}})
                        }
                        _ => json!({"jsonrpc":"2.0","id":request["id"],"result":null}),
                    };
                    write
                        .write_all(format!("{reply}\n").as_bytes())
                        .await
                        .unwrap();
                }
            });
        }
    });
    let output = on(&socket).rup(&["todo", "assign", "7", "nobody"]).await;
    assert_eq!(code(&output), 2, "{}", err(&output));
    let shown = err(&output);
    assert!(
        shown.contains("name:<Rail name>") && shown.contains("Agent id"),
        "{shown}"
    );
}

#[tokio::test]
async fn ax11230c_terminal_read_from_is_after() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let mut seen = stand_in(&socket, false, Vec::new(), &[]);
    let run = on(&socket);
    run.rup(&["terminal", "read", "3", "--from", "120"]).await;
    assert_eq!(request_of(&mut seen, "terminal.read").await["after"], 120);
    let help = run.rup(&["help", "terminal", "read"]).await;
    assert!(out(&help).contains("--from"), "{}", out(&help));
}
