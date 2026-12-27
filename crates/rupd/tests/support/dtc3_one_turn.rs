use super::*;

pub(super) fn rupd_turns(run: &Run) -> Vec<Vec<String>> {
    let projects = run.dir.path().join("config/projects");
    let mut turns = Vec::new();
    let mut open: Vec<String> = Vec::new();
    let conversations = std::fs::read_dir(projects)
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|p| std::fs::read_dir(p.path()).into_iter().flatten().flatten())
        .filter(|f| f.path().extension().is_some_and(|e| e == "jsonl"))
        .filter_map(|f| std::fs::read_to_string(f.path()).ok())
        .filter(|written| written.contains(DOOR_PROMPT));
    for written in conversations {
        for entry in written
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        {
            if entry["type"] == "user" && entry.to_string().contains(r#"from-name=\"rupd\""#) {
                open.push(entry.to_string());
            } else if entry["type"] == "assistant" && !open.is_empty() {
                turns.push(std::mem::take(&mut open));
            }
        }
    }
    turns
}

#[tokio::test]
async fn dtc3_one_job_three_own_todos_and_a_wake_cost_one_turn() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let before = super::dtc4_catch_up::started(&run).len();
    let door = Client::connect(&run.daemon.socket).await.unwrap();
    door.request(
        "daemon.identify",
        json!({"actor":{"kind":"agent","id":run.door,"parent":null}}),
    )
    .await
    .unwrap();
    run.model.pause();
    let job = door
        .request(
            "agent.spawn",
            json!({"name":"job","parent":run.door,"cwd":run.dir.path(),"role":"job",
            "prompt":"Do the held thing",
            "order":{"kind":"work","ask":"Do the held thing","limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    tokio::time::timeout(BOUND, async {
        let mut poll = tokio::time::interval(Duration::from_millis(50));
        loop {
            poll.tick().await;
            let rail = door.request("rail.tree", json!({})).await.unwrap();
            if rail.as_array().unwrap().iter().any(|n| {
                n["id"] == job
                    && n["status"]["kind"] == "working"
                    && n["status_revision"]
                        .as_str()
                        .is_some_and(|r| r.parse::<u32>().unwrap() >= 3)
            }) {
                break;
            }
        }
    })
    .await
    .expect("the Job works on its prompt");
    door.request("agent.wake", json!({"ids":[job]}))
        .await
        .unwrap();
    for title in ["one", "two", "three"] {
        door.request(
            "todo.create",
            json!({"title":title,"owner":{"kind":"agent","id":run.door}}),
        )
        .await
        .unwrap();
    }
    let worker = Client::connect(&run.daemon.socket).await.unwrap();
    worker
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":job,"parent":run.door}}),
        )
        .await
        .unwrap();
    for title in ["first change", "second change"] {
        worker
            .request("todo.create", json!({"title":title}))
            .await
            .unwrap();
        run.compared().await;
    }
    run.model.resume();
    wait(|| super::dtc4_catch_up::started(&run).len() > before).await;
    tokio::time::sleep(Duration::from_secs(5)).await;
    let turns = super::dtc4_catch_up::started(&run);
    assert_eq!(turns.len() - before, 1, "{:#?}", &turns[before..]);
    let notes = turns.last().unwrap().join("\n");
    assert!(notes.contains("[wake]"), "the report's note: {notes}");
    assert!(
        notes.contains("[digest]"),
        "the Job's last quiet digest rides in the same turn: {notes}"
    );
}
