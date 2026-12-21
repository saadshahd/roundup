use super::*;

async fn json_of(run: &Run, args: &[&str]) -> Value {
    let done = run.rup(args).await;
    assert_eq!(code(&done), 0, "{}", err(&done));
    serde_json::from_str(&out(&done)).unwrap()
}

#[tokio::test]
async fn t9432a_mcp_and_rup_carry_the_fields() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s.sock");
    let _requests = stand_in(&socket, false, Vec::new(), &[]);
    for (name, schema) in mcp_tools(&socket).await {
        if name == "todo_create" || name == "todo_update" {
            for field in ["metric", "kill_on"] {
                assert!(schema["properties"][field].is_object(), "{name} {field}");
                assert!(
                    !schema["required"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(field)),
                    "{name} {field}"
                );
            }
        }
    }
    let project = start_daemon().await;
    let run = on(&project.socket);
    let made = json_of(
        &run,
        &[
            "todo",
            "create",
            "bet",
            "--metric",
            "10 signups",
            "--kill-on",
            "2030-01-02",
            "--json",
        ],
    )
    .await;
    assert_eq!(made["metric"], "10 signups");
    assert_eq!(made["kill_on"], "2030-01-02");
    let id = made["id"].to_string();
    let got = json_of(&run, &["todo", "get", &id, "--json"]).await;
    assert_eq!(got["metric"], "10 signups");
    assert_eq!(got["kill_on"], "2030-01-02");
    let moved = json_of(
        &run,
        &["todo", "update", &id, "--kill-on", "2030-02-03", "--json"],
    )
    .await;
    assert_eq!(moved["metric"], "10 signups");
    assert_eq!(moved["kill_on"], "2030-02-03");
    let listed = json_of(&run, &["todo", "list", "--json"]).await;
    assert_eq!(listed[0]["kill_on"], "2030-02-03");
    let bad = run
        .rup(&["todo", "update", &id, "--kill-on", "2030-02-30"])
        .await;
    assert_ne!(code(&bad), 0);
}

#[tokio::test]
async fn t9432c_empty_fields_render_nothing_on_every_surface() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    json_of(&run, &["todo", "create", "plain", "--json"]).await;
    json_of(
        &run,
        &[
            "todo",
            "create",
            "dated",
            "--kill-on",
            "2030-01-02",
            "--json",
        ],
    )
    .await;
    let plain = json_of(&run, &["todo", "get", "1", "--json"]).await;
    assert!(plain.get("metric").is_none() && plain.get("kill_on").is_none());
    let plain_text = out(&run.rup(&["todo", "get", "1"]).await);
    assert!(!plain_text.contains("metric") && !plain_text.contains("kill_on"));
    let dated = json_of(&run, &["todo", "get", "2", "--json"]).await;
    assert_eq!(dated["kill_on"], "2030-01-02");
    assert!(dated.get("metric").is_none());
    let rows = json_of(&run, &["todo", "list", "--json"]).await;
    assert!(rows[0].get("metric").is_none() && rows[0].get("kill_on").is_none());
}

#[tokio::test]
async fn sa11346b_mcp_and_rup_carry_pr_closes() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    let made = json_of(
        &run,
        &[
            "todo",
            "create",
            "step",
            "--pr",
            "12",
            "--pr-closes=false",
            "--json",
        ],
    )
    .await;
    assert_eq!(made["pr_closes"], false);
    let id = made["id"].to_string();
    let got = json_of(&run, &["todo", "get", &id, "--json"]).await;
    assert_eq!(got["pr_closes"], false);
    let flipped = json_of(&run, &["todo", "update", &id, "--pr-closes=true", "--json"]).await;
    assert_eq!(flipped["pr_closes"], Value::Null);
}
