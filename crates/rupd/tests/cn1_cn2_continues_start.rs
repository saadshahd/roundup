use crate::child_run;
use child_run::{BOUND, Run};
use serde_json::{Value, json};

async fn start() -> Run {
    Run::start_with(|dir| std::fs::write(dir.join("channel-deadline-ms"), "5000").unwrap()).await
}

async fn ended(run: &Run, ask: &str, done: String, note: Option<&str>) -> String {
    let id = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"sweep","cwd":run.dir.path(),"parent":null,"pin":{"facts":["one","two"],"draft":"d"},
                "order":{"kind":"work","ask":ask,"done":done,"limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    has_conversation(run, &id).await;
    run.user
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
    if let Some(text) = note {
        run.user
            .request(
                "pad.create",
                json!({"name": format!("note-{id}"), "text": text}),
            )
            .await
            .unwrap();
    }
    id
}

async fn has_conversation(run: &Run, id: &str) {
    tokio::time::timeout(BOUND, async {
        loop {
            let tree = run.user.request("rail.tree", ()).await.unwrap();
            let mut nodes = tree.as_array().unwrap().iter();
            if nodes.any(|node| node["id"] == id && node["has_conversation"] == true) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the program named its conversation");
}

async fn unread(run: &Run, id: &str, count: usize) {
    if let Ok(entries) = std::fs::read_dir(run.dir.path().join("config/sessions")) {
        entries.for_each(|f| std::fs::remove_file(f.unwrap().path()).unwrap());
    }
    for n in 0..count {
        run.user
            .request(
                "message.send",
                json!({"to":id,"kind":"note","body":format!("{n}{}", "u".repeat(3000))}),
            )
            .await
            .unwrap();
    }
}

async fn open_jobs(run: &Run, count: usize) {
    for n in 0..count {
        run.user
            .request(
                "agent.spawn",
                json!({"name":format!("open {n}"),"cwd":run.dir.path(),"parent":null,
                    "order":{"kind":"work","ask":"keep open","limits":[]}}),
            )
            .await
            .unwrap();
    }
}

async fn first_body(run: &Run, id: &str) -> String {
    let received = run.dir.path().join(format!("received-{id}.jsonl"));
    tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&received)
                && let Some(line) = text.lines().next()
            {
                let frame: Value = serde_json::from_str(line).unwrap();
                let content = frame["message"]["content"].as_str().unwrap();
                let inner = content.split_once(">\n").unwrap().1;
                return inner
                    .rsplit_once("\n</cross-session-message>")
                    .map_or(inner, |(body, _)| body)
                    .to_owned();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Continues Agent's first prompt is delivered")
}

async fn pick_up(run: &Run, id: &str) -> String {
    run.user
        .request("agent.pickUp", json!({"id": id}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn cn1_an_oversize_continues_prompt_is_cut_and_names_the_note_pad_or_the_predecessor() {
    let run = start().await;
    let a = ended(
        &run,
        &"w".repeat(200),
        "d".repeat(3000),
        Some(&"n".repeat(20_000)),
    )
    .await;
    let bare = ended(&run, &"w".repeat(200), "d".repeat(3000), None).await;
    unread(&run, &a, 4).await;
    unread(&run, &bare, 4).await;
    open_jobs(&run, 60).await;

    let b = pick_up(&run, &a).await;
    let body = first_body(&run, &b).await;
    assert!(body.len() <= 8192, "with a note Pad: {}", body.len());
    assert!(body.contains(&"d".repeat(3000)), "with a note Pad: {body}");
    assert!(body.contains(&format!("Pad `note-{a}`")), "{body}");
    assert!(body.contains("The note is cut here"), "{body}");

    let c = pick_up(&run, &bare).await;
    let body = first_body(&run, &c).await;
    assert!(body.len() <= 8192, "without a note Pad: {}", body.len());
    assert!(
        body.contains(&"d".repeat(3000)),
        "without a note Pad: {body}"
    );
    assert!(body.contains("Rail name is `"), "{body}");
}

#[tokio::test]
async fn cn1_a_continues_prompt_within_the_limit_is_written_unchanged() {
    let run = start().await;
    let a = ended(&run, "do it", "done".into(), Some("Next step: finish")).await;
    let b = pick_up(&run, &a).await;
    let body = first_body(&run, &b).await;
    assert!(body.contains("Next step: finish"), "{body}");
    assert!(!body.contains("is cut here"), "{body}");
    assert!(!body.contains("Rail name is `sweep`"), "{body}");
    assert!(body.len() < 8192, "{}", body.len());
}

async fn todo(run: &Run, title: &str, owner: &str) -> u64 {
    let made = run
        .user
        .request("todo.create", json!({"title": title}))
        .await
        .unwrap();
    let id = made["id"].as_u64().unwrap();
    run.user
        .request(
            "todo.assign",
            json!({"id": id, "owner": {"kind":"agent","id":owner}}),
        )
        .await
        .unwrap();
    id
}

async fn owner_of(run: &Run, id: u64) -> Value {
    let listed = run.user.request("todo.list", json!({})).await.unwrap();
    listed
        .as_array()
        .unwrap()
        .iter()
        .find(|todo| todo["id"] == id)
        .unwrap()["owner"]
        .clone()
}

#[tokio::test]
async fn cn2_a_continues_agent_takes_over_the_stopped_predecessors_open_todos() {
    let run = start().await;
    let a = ended(&run, "do it", "done".into(), Some("Next step: finish")).await;
    let other = ended(&run, "other", "done".into(), None).await;
    let open = todo(&run, "open", &a).await;
    let theirs = todo(&run, "theirs", &other).await;
    let closed = todo(&run, "closed", &a).await;
    run.user
        .request("todo.complete", json!({"id": closed}))
        .await
        .unwrap();
    let b = pick_up(&run, &a).await;
    assert_eq!(owner_of(&run, open).await["id"], b);
    assert_eq!(owner_of(&run, theirs).await["id"], other);
    assert_eq!(owner_of(&run, closed).await["id"], a);
}

#[tokio::test]
async fn cn2_a_predecessor_that_is_not_found_leaves_no_open_todo_owned() {
    let run = start().await;
    let a = ended(&run, "do it", "done".into(), Some("Next step: finish")).await;
    let first = todo(&run, "first", &a).await;
    let second = todo(&run, "second", &a).await;
    let b = pick_up(&run, &a).await;
    let rail = run.user.request("rail.tree", ()).await.unwrap();
    assert!(
        !rail.as_array().unwrap().iter().any(|n| n["id"] == a),
        "{rail}"
    );
    for id in [first, second] {
        assert_eq!(owner_of(&run, id).await["id"], b);
    }
    let listed = run.user.request("todo.list", json!({})).await.unwrap();
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .all(|todo| todo["owner"]["id"] != a),
        "{listed}"
    );
}

#[tokio::test]
async fn cn3_an_oversize_unread_carry_without_a_note_pad_names_the_rail_name_not_a_pad() {
    let run = start().await;
    let a = ended(&run, "migrate", "d".repeat(100), None).await;
    unread(&run, &a, 14).await;
    let b = pick_up(&run, &a).await;
    let body = first_body(&run, &b).await;
    assert!(body.len() <= 8192, "{}", body.len());
    assert!(body.contains("Rail name is `"), "{body}");
    assert!(!body.contains("pad_read"), "{body}");
}
