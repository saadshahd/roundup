use super::*;

fn side_error(output: &std::process::Output) -> Value {
    let text = err(output);
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(out(output).is_empty());
    serde_json::from_str::<Value>(&text).unwrap()["error"].clone()
}

#[tokio::test]
async fn i12067a_actions_json_errors_are_one_json_line() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("a.sock");
    let row = json!({"name":"models.status","label":"Status","keys":"","args":[],"available":true,"source":"user","summary":"Show status"});
    let _seen = stand_in(&socket, false, vec![("action.list", json!([row]))], &[]);
    let run = on(&socket).acting_as(None);

    let unknown = run.rup(&["do", "models.stats", "--json"]).await;
    assert_eq!(code(&unknown), 1);
    let error = side_error(&unknown);
    assert_eq!(error["message"], "unknown action \"models.stats\"");
    let hint = error["hint"].as_str().unwrap();
    assert!(
        hint.contains("models.status") && hint.contains("run \"rup actions\""),
        "{hint}"
    );

    let bad = run.rup(&["do", "models.status", "extra=1", "--json"]).await;
    assert_eq!(code(&bad), 1);
    let error = side_error(&bad);
    assert!(error["message"].as_str().unwrap().contains("extra"));
    assert!(error["hint"].as_str().unwrap().contains("rup actions"));

    let plain = run.rup(&["do", "models.stats"]).await;
    assert_eq!(code(&plain), 1);
    assert!(
        err(&plain).starts_with("rup: unknown action"),
        "{}",
        err(&plain)
    );

    let absent = on(&dir.path().join("absent.sock"))
        .acting_as(None)
        .rup(&["do", "models.status", "--json"])
        .await;
    assert_eq!(code(&absent), 1);
    assert_eq!(side_error(&absent)["code"], "NO_DAEMON");
}

#[tokio::test]
async fn i12067a_data_and_ext_json_errors_are_one_json_line() {
    let dir = tempfile::tempdir().unwrap();
    let run = on(&dir.path().join("absent.sock"));
    for args in [
        &[
            "data", "fork", "x", "--name", "n", "--colour", "red", "--json",
        ][..],
        &["ext", "list", "--json"],
    ] {
        let output = run.rup(args).await;
        assert_eq!(code(&output), 1, "{args:?}");
        assert_eq!(side_error(&output)["code"], "NO_DAEMON", "{args:?}");
    }
    let socket = dir.path().join("up.sock");
    let _seen = stand_in(&socket, false, Vec::new(), &[]);
    let usage = on(&socket).rup(&["ext", "bogus", "--json"]).await;
    assert_eq!(code(&usage), 2);
    assert_eq!(side_error(&usage)["code"], "USAGE");
    let usage = run.rup(&["data", "bogus", "--json"]).await;
    assert_eq!(code(&usage), 2);
    assert_eq!(side_error(&usage)["code"], "USAGE");

    let plain = run.rup(&["ext", "list"]).await;
    assert!(err(&plain).starts_with("rup: no Daemon"), "{}", err(&plain));
}

#[tokio::test]
async fn i12067a_events_json_connection_loss_is_one_json_line() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("e.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (read, mut write) = stream.into_split();
            let mut lines = BufReader::new(read).lines();
            if let Some(line) = lines.next_line().await.unwrap() {
                let request: Value = serde_json::from_str(&line).unwrap();
                let reply = json!({"jsonrpc":"2.0","id":request["id"],"result":{"head":3}});
                write
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .unwrap();
            }
        }
    });
    let run = on(&socket);
    let lost = run.rup(&["events", "--follow", "--json"]).await;
    assert_eq!(code(&lost), 1);
    let error = side_error(&lost);
    assert_eq!(error["message"], "connection lost after event 3");
    assert_eq!(error["hint"], "resume with --after 3");

    let plain = run.rup(&["events", "--follow"]).await;
    assert_eq!(
        err(&plain).trim(),
        "rup: connection lost after event 3; resume with --after 3"
    );
}
