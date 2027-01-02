use std::sync::Arc;

use serde_json::{Value, json};

use super::*;
use crate::Daemon;
use crate::auto_tests::{as_door, call, door, running_daemon};

const CONVERSATION: &str = "00000000-0000-4000-8000-000000009919";

struct Run {
    daemon: Daemon,
    store: Arc<Settlements>,
    door: String,
    dir: tempfile::TempDir,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let daemon = running_daemon(dir.path());
        let door = door(&daemon).await;
        let store = Arc::new(
            Settlements::open(&dir.path().join("settled.db"))
                .unwrap()
                .without_quiet(),
        );
        store.migrate().unwrap();
        let run = Self {
            daemon,
            store,
            door,
            dir,
        };
        run.stop(&run.door).await;
        run
    }

    async fn spawn(&self, params: Value) -> String {
        let mut params = params;
        params["cwd"] = json!(self.dir.path());
        as_door(&self.daemon, &self.door, "agent.spawn", params).await["id"]
            .as_str()
            .unwrap()
            .into()
    }

    async fn name(&self, id: &str) -> String {
        let tree = call(&self.daemon, "rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()["name"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn consult(&self) -> String {
        self.spawn(json!({"role":"consult"})).await
    }

    async fn job(&self) -> String {
        let order = json!({"kind":"work","ask":"Do it","done":"Done","limits":[]});
        self.spawn(json!({"role":"job","order":order})).await
    }

    async fn start_session(&self, id: &str) {
        let attempt = self.attempt(id).await;
        let payload =
            json!({"hook_event_name":"SessionStart","session_id":CONVERSATION,"source":"startup"});
        call(
            &self.daemon,
            "agent.signal",
            json!({"id":id,"attempt":attempt,"payload":payload}),
        )
        .await;
    }

    async fn attempt(&self, id: &str) -> String {
        let tree = call(&self.daemon, "rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()["attempt"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn stop(&self, id: &str) {
        let node = call(&self.daemon, "rail.tree", Value::Null).await;
        let attempt = serde_json::to_value(&node)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .map(|n| n["attempt"].clone())
            .unwrap();
        for event in ["UserPromptSubmit", "Stop"] {
            let payload = json!({"hook_event_name":event,"prompt":"go"});
            let signal = json!({"id":id,"attempt":attempt,"payload":payload});
            call(&self.daemon, "agent.signal", signal).await;
        }
    }

    async fn report_without_output(&self, id: &str) {
        let tree = call(&self.daemon, "rail.tree", Value::Null).await;
        let attempt = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .map(|n| n["attempt"].as_str().unwrap().to_owned())
            .unwrap();
        let report = serde_json::from_value(json!({
            "order_revision": null, "report": "", "attempt": attempt, "home": null,
            "author": {"kind":"agent","id":id,"parent":null},
            "request": {"project":"p","id":id,"key":"k","delivery":"1",
                "target":{"id":"t","revision":"1"},
                "result":"done","next":"","state":"reported",
                "check":{"kind":"unsupported","source":"s"}},
            "instruction": {"revision":"1","agent":id,"workstream":null,"kind":"message","message":1,"text":"t"},
            "publication": null,
        }))
        .unwrap();
        self.daemon
            .sender
            .get()
            .unwrap()
            .record_result(report)
            .unwrap();
    }

    async fn pass(&self) {
        self.take_in(&self.notes("[digest]").await).await;
        self.settle().await;
    }

    async fn settle(&self) {
        let reader = self.daemon.reader();
        let messages = self.daemon.sender.get().unwrap().clone();
        let state = reader.load_state().await.unwrap();
        settle_all(&reader, &messages, &self.store, &state).await;
    }

    async fn notes(&self, marker: &str) -> Vec<Value> {
        call(&self.daemon, "message.list", json!({"to":self.door}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["body"].as_str().unwrap().starts_with(marker))
            .cloned()
            .collect()
    }

    async fn take_in(&self, notes: &[Value]) {
        let db = Connection::open(self.dir.path().join("data/project.db")).unwrap();
        db.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        for id in notes.iter().filter(|n| n["status"] == "pending") {
            db.execute(
                "UPDATE messages SET status = 'delivered' WHERE id = ?1",
                [id["id"].as_i64().unwrap()],
            )
            .unwrap();
        }
    }
}

#[tokio::test]
async fn dcl6_quiescence_with_idle_consult_costs_one_door_turn() {
    let run = Run::start().await;
    let consult = run.consult().await;
    run.pass().await;
    assert!(run.notes("[settled]").await.is_empty());
    run.stop(&consult).await;
    run.pass().await;
    run.pass().await;
    let first = run.notes("[settled]").await;
    assert_eq!(first.len(), 1, "one note for the whole change period");
    run.take_in(&first).await;
    run.stop(&run.door).await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
    run.stop(&consult).await;
    run.pass().await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 2);
}

#[tokio::test]
async fn dcl6_door_reply_and_restart_do_not_rearm_settlement() {
    let run = Run::start().await;
    let consult = run.consult().await;
    run.stop(&consult).await;
    run.pass().await;
    let first = run.notes("[settled]").await;
    run.take_in(&first).await;
    let reopened = Settlements::open(&run.dir.path().join("settled.db"))
        .unwrap()
        .without_quiet();
    let run = Run {
        store: Arc::new(reopened),
        ..run
    };
    run.stop(&run.door).await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
}

#[tokio::test]
async fn dcl6_open_job_blocks_settlement_until_door_decides() {
    let run = Run::start().await;
    let job = run.job().await;
    run.stop(&job).await;
    run.pass().await;
    assert!(run.notes("[settled]").await.is_empty());
    let stop = run.notes("[stopped]").await;
    assert_eq!(stop.len(), 1);
    assert!(stop[0]["body"].as_str().unwrap().contains("resume"));
    run.pass().await;
    assert_eq!(
        run.notes("[stopped]").await.len(),
        1,
        "told once while pending"
    );
    run.take_in(&stop).await;
    run.pass().await;
    assert_eq!(run.notes("[stopped]").await.len(), 1);
    assert_eq!(
        run.notes("[settled]").await.len(),
        1,
        "settles after the Door chose"
    );
}

#[tokio::test]
async fn scl9784c_a_reported_job_is_not_in_the_settlement_stop() {
    let run = Run::start().await;
    let reported = run.job().await;
    let silent = run.job().await;
    run.stop(&reported).await;
    run.stop(&silent).await;
    run.report_without_output(&reported).await;
    run.pass().await;
    let stop = run.notes("[stopped]").await;
    assert_eq!(stop.len(), 1);
    let body = stop[0]["body"].as_str().unwrap();
    let named: Vec<&str> = body
        .split(" has no report")
        .next()
        .unwrap()
        .rsplit("but ")
        .next()
        .unwrap()
        .split(", ")
        .collect();
    let tree = call(&run.daemon, "rail.tree", Value::Null).await;
    let name = |id: &str| {
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()["name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    assert_eq!(named, [name(&silent)], "{body}");
    for offered in ["`agent_resume`", "`agent_spawn`", "`agent_stop`"] {
        assert!(body.contains(offered), "{body}");
    }
    assert!(!body.contains("accept"), "{body}");
}

#[tokio::test]
async fn scl9784d_a_reported_job_is_cleared_and_an_unreported_one_is_not_finished() {
    let run = Run::start().await;
    let reported = run.job().await;
    let silent = run.job().await;
    run.stop(&reported).await;
    run.stop(&silent).await;
    run.report_without_output(&reported).await;
    let result = as_door(
        &run.daemon,
        &run.door,
        "workstream.clear_finished",
        json!({"id": run.door, "agents": [reported, silent]}),
    )
    .await;
    let cleared: Vec<_> = result["cleared"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].clone())
        .collect();
    let refused: Vec<_> = result["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (i["id"].clone(), i["reason"].clone()))
        .collect();
    assert_eq!(cleared, [json!(reported)], "{result}");
    assert_eq!(refused, [(json!(silent), json!("unreported"))], "{result}");
}

#[tokio::test]
async fn scl9919a_a_stopped_job_is_not_in_the_settlement_stop() {
    let run = Run::start().await;
    let job = run.job().await;
    run.stop(&job).await;
    as_door(&run.daemon, &run.door, "agent.stop", json!({"id": job})).await;
    run.pass().await;
    assert!(run.notes("[stopped]").await.is_empty());
    let result = as_door(
        &run.daemon,
        &run.door,
        "workstream.clear_finished",
        json!({"id": run.door, "agents": [job]}),
    )
    .await;
    assert_eq!(result["cleared"], json!([]), "{result}");
    assert_eq!(result["refused"][0]["id"], json!(job), "{result}");
    assert_eq!(result["refused"][0]["reason"], "unreported", "{result}");
}

#[tokio::test]
async fn scl9919a_a_resumed_job_is_open_again() {
    let run = Run::start().await;
    let job = run.job().await;
    run.start_session(&job).await;
    run.stop(&job).await;
    as_door(&run.daemon, &run.door, "agent.stop", json!({"id": job})).await;
    run.pass().await;
    assert!(run.notes("[stopped]").await.is_empty());
    as_door(&run.daemon, &run.door, "agent.resume", json!({"id": job})).await;
    assert_ne!(run.attempt(&job).await, "1");
    run.stop(&job).await;
    run.pass().await;
    let stop = run.notes("[stopped]").await;
    assert_eq!(stop.len(), 1);
    assert!(
        stop[0]["body"]
            .as_str()
            .unwrap()
            .contains(&run.name(&job).await),
        "{stop:?}"
    );
}

#[tokio::test]
async fn scl9919b_a_resumed_order_carries_the_key_and_delivery() {
    let run = Run::start().await;
    let job = run.job().await;
    run.start_session(&job).await;
    run.stop(&job).await;
    as_door(&run.daemon, &run.door, "agent.stop", json!({"id": job})).await;
    as_door(&run.daemon, &run.door, "agent.resume", json!({"id": job})).await;
    let order = json!({"kind":"work","ask":"Do it again","done":"Done","limits":[]});
    as_door(
        &run.daemon,
        &run.door,
        "agent.setOrder",
        json!({"id": job, "order": order}),
    )
    .await;
    let read = call(
        &run.daemon,
        "agent.instructions",
        json!({"project": run.daemon.project_key, "id": job}),
    )
    .await;
    let deliveries = read["deliveries"].as_array().unwrap();
    let again = deliveries.last().unwrap();
    assert_ne!(again["attempt"], deliveries[0]["attempt"]);
    let (id, text) = (
        again["id"].as_str().unwrap(),
        again["text"].as_str().unwrap(),
    );
    assert!(text.contains(&format!("\"delivery\":\"{id}\"")), "{text}");
    assert!(text.contains(&format!("\"report-{id}\"")), "{text}");
}

#[tokio::test]
async fn dtc2_a_deferred_digest_does_not_hold_back_the_stop_note() {
    let run = Run::start().await;
    let job = run.job().await;
    run.stop(&job).await;
    let entry = contracts::agent::DigestEntry {
        name: "open-job".into(),
        kind: Kind::Idle,
        earlier: Vec::new(),
        answered: false,
        last: String::new(),
        todos: 0,
        link: None,
        pads: vec![],
    };
    let messages = run.daemon.sender.get().unwrap().clone();
    messages.push_digest(&run.door, &job, &entry, true).await;
    assert_eq!(run.notes("[digest]").await.len(), 1);
    run.settle().await;
    assert_eq!(run.notes("[stopped]").await.len(), 1);
}

#[tokio::test]
async fn scl9784a_a_delivered_order_carries_the_key_and_delivery() {
    let run = Run::start().await;
    let job = run.job().await;
    let consult = run.consult().await;
    let run = &run;
    let read = |id: String| async move {
        call(
            &run.daemon,
            "agent.instructions",
            json!({"project": run.daemon.project_key, "id": id}),
        )
        .await
    };
    let job = read(job).await;
    let delivery = &job["deliveries"][0];
    let id = delivery["id"].as_str().unwrap();
    let text = delivery["text"].as_str().unwrap();
    assert!(text.contains(&format!("\"delivery\":\"{id}\"")), "{text}");
    assert!(text.contains(&format!("\"report-{id}\"")), "{text}");
    let consult = read(consult).await;
    assert!(
        consult["deliveries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| !d["text"].as_str().unwrap().contains("message_report"))
    );
}

impl Run {
    async fn pad(&self, name: &str) {
        self.pad_by(&self.door, name).await;
    }

    async fn pad_by(&self, writer: &str, name: &str) {
        as_door(
            &self.daemon,
            writer,
            "pad.create",
            json!({"name": name, "text": "notes"}),
        )
        .await;
        call(
            &self.daemon,
            "pad.move",
            json!({"name": name, "home": self.door}),
        )
        .await;
    }

    async fn pad_names(&self) -> Vec<String> {
        let pads = call(&self.daemon, "pad.list", Value::Null).await;
        pads.as_array()
            .unwrap()
            .iter()
            .map(|p| p["name"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn job_ordering(&self, ask: &str) -> String {
        let order = json!({"kind":"work","ask":ask,"done":"Done","limits":[]});
        self.spawn(json!({"role":"job","order":order})).await
    }

    async fn open_job_settled(&self, job: &str) {
        self.stop(job).await;
        self.pass().await;
        let stop = self.notes("[stopped]").await;
        self.take_in(&stop).await;
        self.pass().await;
    }
}

#[tokio::test]
async fn scl11244a_a_pad_an_open_jobs_order_names_stays_and_an_unnamed_pad_leaves() {
    let run = Run::start().await;
    run.pad("audit").await;
    run.pad("scratch").await;
    let job = run.job_ordering("Fix 11244: read the Pad audit").await;
    run.open_job_settled(&job).await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
    assert_eq!(run.pad_names().await, ["audit"]);
}

#[tokio::test]
async fn pu15_a_settle_keeps_what_a_pickup_of_a_stopped_agent_needs() {
    let run = Run::start().await;
    run.pad("audit").await;
    run.pad("scratch").await;
    let job = run.job_ordering("Read the Pad audit").await;
    let note = format!("note-{job}");
    run.pad_by(&job, &note).await;
    run.stop(&job).await;
    call(&run.daemon, "agent.stop", json!({"id": job})).await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
    assert_eq!(run.pad_names().await, ["audit".to_owned(), note]);
}

#[tokio::test]
async fn scl11291a_a_pad_named_inside_a_longer_word_is_not_kept() {
    let run = Run::start().await;
    run.pad("key").await;
    run.pad("audit").await;
    let job = run
        .job_ordering("Read audit. Fix the keyboard monkey key-2")
        .await;
    run.open_job_settled(&job).await;
    assert_eq!(run.pad_names().await, ["audit"]);
}

#[tokio::test]
async fn scl11244c_once_the_job_has_reported_the_next_settle_clears_its_pad() {
    let run = Run::start().await;
    run.pad("audit").await;
    let job = run.job_ordering("Read the Pad audit").await;
    run.open_job_settled(&job).await;
    assert_eq!(run.pad_names().await, ["audit"]);
    run.report_without_output(&job).await;
    run.stop(&job).await;
    run.pass().await;
    assert!(run.pad_names().await.is_empty());
}

#[tokio::test]
async fn sw11629a_a_starting_child_holds_the_settle() {
    let run = Run::start().await;
    let done = run.consult().await;
    run.stop(&done).await;
    let starting = run.consult().await;
    let tree = call(&run.daemon, "rail.tree", Value::Null).await;
    let node = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == starting)
        .unwrap();
    assert_eq!(node["status"]["label"], "starting");
    run.pass().await;
    run.pass().await;
    assert!(run.notes("[settled]").await.is_empty());
    run.stop(&starting).await;
    run.pass().await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
}

#[tokio::test]
async fn sw11629c_a_job_with_no_report_is_kept_by_the_settle_clear() {
    let run = Run::start().await;
    let silent = run.job().await;
    run.stop(&silent).await;
    call(&run.daemon, "agent.stop", json!({"id": silent})).await;
    let result = as_door(
        &run.daemon,
        &run.door,
        "workstream.clear_finished",
        json!({"id": run.door, "agents": [silent]}),
    )
    .await;
    assert_eq!(result["cleared"], json!([]), "{result}");
    assert_eq!(result["refused"][0]["reason"], "unreported", "{result}");
}

#[tokio::test]
async fn sw11629b_such_an_agent_does_not_let_a_workstream_settle() {
    let run = Run::start().await;
    let done = run.consult().await;
    run.stop(&done).await;
    let busy = run.consult().await;
    let attempt = run.attempt(&busy).await;
    let signal = |payload: Value| {
        call(
            &run.daemon,
            "agent.signal",
            json!({"id": busy, "attempt": attempt, "payload": payload}),
        )
    };
    signal(json!({"hook_event_name":"UserPromptSubmit","prompt":"go"})).await;
    signal(json!({"hook_event_name":"SubagentStart","agent_id":"bg1"})).await;
    signal(json!({"hook_event_name":"Stop"})).await;
    run.pass().await;
    run.pass().await;
    assert!(run.notes("[settled]").await.is_empty());
    signal(json!({"hook_event_name":"SubagentStop","agent_id":"bg1"})).await;
    run.pass().await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
}

#[tokio::test]
async fn sw11629c_a_reported_job_is_still_cleared_and_stopped() {
    let run = Run::start().await;
    let job = run.job().await;
    run.stop(&job).await;
    run.report_without_output(&job).await;
    let result = as_door(
        &run.daemon,
        &run.door,
        "workstream.clear_finished",
        json!({"id": run.door, "agents": [job]}),
    )
    .await;
    assert_eq!(result["cleared"][0]["id"], json!(job), "{result}");
    assert_eq!(result["refused"], json!([]), "{result}");
    let tree = call(&run.daemon, "rail.tree", Value::Null).await;
    assert!(
        tree.as_array()
            .unwrap()
            .iter()
            .all(|n| n["id"] != json!(job))
    );
}

#[tokio::test]
async fn sc12023a_a_spawned_child_holds_the_settle_until_its_first_turn_ends() {
    let run = Run::start().await;
    let done = run.consult().await;
    run.stop(&done).await;
    let child = run.consult().await;
    let attempt = run.attempt(&child).await;
    call(
        &run.daemon,
        "agent.signal",
        json!({"id": child, "attempt": attempt, "payload": {"hook_event_name":"SessionStart","session_id":CONVERSATION,"source":"startup"}}),
    )
    .await;
    run.pass().await;
    run.pass().await;
    assert!(run.notes("[settled]").await.is_empty());
    assert!(run.notes("[stopped]").await.is_empty());
    run.stop(&child).await;
    run.pass().await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
}

#[tokio::test]
async fn dcl6c_a_settle_whose_store_fails_is_tried_again_and_told_once() {
    let run = Run::start().await;
    let done = run.consult().await;
    run.stop(&done).await;
    run.take_in(&run.notes("[digest]").await).await;
    let reader = run.daemon.reader();
    let messages = run.daemon.sender.get().unwrap().clone();
    let state = reader.load_state().await.unwrap();
    let writes = |on: bool| run.store.0.lock().pragma_update(None, "query_only", on);

    writes(true).unwrap();
    let owed = settle_all(&reader, &messages, &run.store, &state)
        .await
        .expect("a failed settle is owed");
    assert!(run.notes("[settled]").await.is_empty());
    assert_eq!(owed.doors, HashSet::from([run.door.clone()]));

    writes(false).unwrap();
    let doors: Vec<String> = owed.doors.into_iter().collect();
    let next = settle_doors(&reader, &messages, &run.store, &state, &doors).await;
    assert!(next.is_none(), "nothing is owed once the settle is stored");
    assert_eq!(run.notes("[settled]").await.len(), 1);
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
}

#[tokio::test]
async fn sc12023b_a_child_that_starts_before_the_send_holds_the_note() {
    let run = Run::start().await;
    let done = run.consult().await;
    run.stop(&done).await;
    let reader = run.daemon.reader();
    let messages = run.daemon.sender.get().unwrap().clone();
    let stale = reader.load_state().await.unwrap();
    let late = run.consult().await;
    settle_all(&reader, &messages, &run.store, &stale).await;
    assert!(run.notes("[settled]").await.is_empty());
    run.stop(&late).await;
    run.pass().await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
}

#[tokio::test]
async fn sc12023c_an_undelivered_child_does_not_hide_its_siblings_end() {
    let run = Run::start().await;
    let (unread, done) = (run.job().await, run.job().await);
    run.stop(&done).await;
    run.take_in(&run.notes("[digest]").await).await;
    let reader = run.daemon.reader();
    let messages = run.daemon.sender.get().unwrap().clone();
    let mut state = reader.load_state().await.unwrap();
    let silent = json!({"id":unread,"attempt":"1","status_revision":"2",
        "status":{"kind":"idle","label":"idle","since":0,"finished":"0"}});
    assert!(state.fold_agent_status(&serde_json::from_value(silent).unwrap()));

    settle_all(&reader, &messages, &run.store, &state).await;
    assert!(
        run.notes("[stopped]").await.is_empty(),
        "its turn may start"
    );

    state.replace_undelivered([(unread, "no receipt".to_owned())].into());
    settle_all(&reader, &messages, &run.store, &state).await;
    let stopped = run.notes("[stopped]").await;
    assert_eq!(stopped.len(), 1);
    let name = run.name(&done).await;
    assert!(stopped[0]["body"].as_str().unwrap().contains(&name));
}

#[tokio::test]
async fn dsg4a_a_child_that_fails_after_its_report_is_told_with_the_report() {
    let run = Run::start().await;
    let child = run.job().await;
    run.report_without_output(&child).await;
    let failed = |state: &DigestState| {
        messages::digest::Seen::default()
            .entry_of_state(&child, state, false)
            .unwrap()
            .last
    };

    let attempt = run.attempt(&child).await;
    for payload in [
        json!({"hook_event_name":"UserPromptSubmit","prompt":"go"}),
        json!({"hook_event_name":"StopFailure","error":"rate_limit"}),
    ] {
        let signal = json!({"id":child,"attempt":attempt,"payload":payload});
        call(&run.daemon, "agent.signal", signal).await;
    }
    let state = run.daemon.reader().load_state().await.unwrap();
    assert!(
        failed(&state).starts_with("done (then: "),
        "{}",
        failed(&state)
    );
}

#[tokio::test]
async fn sc12023d_a_message_to_an_ended_child_does_not_hide_its_siblings_end() {
    let run = Run::start().await;
    let (gone, done) = (run.consult().await, run.job().await);
    run.stop(&gone).await;
    run.stop(&done).await;
    let note = json!({"to":gone,"kind":"note","body":"Look at this"});
    as_door(&run.daemon, &run.door, "message.send", note).await;
    run.pass().await;
    assert!(run.notes("[stopped]").await.is_empty(), "it may arrive");

    call(&run.daemon, "agent.stop", json!({"id":gone})).await;
    run.pass().await;
    let stopped = run.notes("[stopped]").await;
    assert_eq!(stopped.len(), 1);
    let name = run.name(&done).await;
    assert!(stopped[0]["body"].as_str().unwrap().contains(&name));
}

#[tokio::test]
async fn ap2b_a_door_resting_at_done_is_told_its_children_settled() {
    let run = Run::start().await;
    let done = run.consult().await;
    run.stop(&done).await;
    let attempt = run.attempt(&run.door).await;
    let payload = json!({"hook_event_name":"SessionEnd","reason":"other"});
    let signal = json!({"id":run.door,"attempt":attempt,"payload":payload});
    call(&run.daemon, "agent.signal", signal).await;
    let reader = run.daemon.reader();
    let state = reader.load_state().await.unwrap();
    let door = state.node(&run.door).unwrap();
    assert_eq!(door.status.as_ref().unwrap().kind, contracts::Kind::Done);
    assert!(door.terminal_id.is_some());

    run.pass().await;
    run.pass().await;
    assert_eq!(run.notes("[settled]").await.len(), 1);
}
