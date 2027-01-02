use super::dtc3_one_turn::rupd_turns;
use super::*;

struct Job {
    id: String,
    client: Client,
}

impl Run {
    async fn as_door(&self) -> Client {
        let door = Client::connect(&self.daemon.socket).await.unwrap();
        door.request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":self.door,"parent":null}}),
        )
        .await
        .unwrap();
        door
    }

    async fn spawn_job(&self, door: &Client, name: &str) -> Job {
        let id = door
            .request(
                "agent.spawn",
                json!({"name":name,"parent":self.door,"cwd":self.dir.path(),"role":"job",
                "prompt":"Do the one thing.",
                "order":{"kind":"work","ask":"Do the one thing.","limits":[]}}),
            )
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let client = Client::connect(&self.daemon.socket).await.unwrap();
        client
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":id,"parent":self.door}}),
            )
            .await
            .unwrap();
        self.idle(&id, 2).await;
        Job { id, client }
    }

    async fn hold_turn(&self) {
        self.model.pause();
        self.user
            .request(
                "message.send",
                json!({"to":self.door,"kind":"note","body":"Do the held thing"}),
            )
            .await
            .unwrap();
        wait(|| {
            let tree = latest_snapshot(self.dir.path());
            tree.iter().any(|v| {
                v["nodes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|n| n["id"] == self.door && n["status"]["kind"] == "working")
            })
        })
        .await;
    }

    async fn release_turn(&self, jobs: &[Job]) {
        wait(|| {
            latest_snapshot(self.dir.path()).is_some_and(|v| {
                let nodes = v["nodes"].as_array().unwrap();
                jobs.iter().all(|job| {
                    nodes
                        .iter()
                        .any(|n| n["id"] == job.id && n["status"]["kind"] == "done")
                })
            })
        })
        .await;
        self.compared().await;
        self.model.resume();
    }

    async fn report_and_end(&self, job: &Job, report: &str) {
        job.client
            .request(
                "message.send",
                json!({"to":self.door,"kind":"note","body":report}),
            )
            .await
            .unwrap();
        self.user
            .request("agent.stop", json!({"id":job.id}))
            .await
            .unwrap();
    }

    async fn started_by_rupd(&self, before: usize, at_least: usize) -> Vec<Vec<String>> {
        let own = |run: &Self| {
            let mut turns = started(run).split_off(before);
            turns.retain(|turn| {
                turn.iter()
                    .any(|e| !e.contains("[settled]") && !e.contains("[stopped]"))
            });
            turns
        };
        wait(|| own(self).len() >= at_least).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        own(self)
    }

    async fn calm(&self) {
        let seen = std::cell::Cell::new((started(self).len(), std::time::Instant::now()));
        wait(|| {
            let now = started(self).len();
            if now != seen.get().0 {
                seen.set((now, std::time::Instant::now()));
            }
            seen.get().1.elapsed() >= Duration::from_secs(2)
        })
        .await;
    }

    async fn open_todo(&self, job: &Job) {
        job.client
            .request("todo.create", json!({"title":"left open"}))
            .await
            .unwrap();
    }
}

pub(super) fn started(run: &Run) -> Vec<Vec<String>> {
    rupd_turns(run)
        .into_iter()
        .filter(|turn| turn[0].contains(r#"from-name=\"rupd\""#))
        .collect()
}

fn digests(turn: &[String]) -> Vec<&String> {
    turn.iter().filter(|e| e.contains("[digest]")).collect()
}

#[tokio::test]
async fn dtc4_eight_reports_during_one_turn_cost_one_turn() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let door = run.as_door().await;
    let mut jobs = Vec::new();
    for n in 0..8 {
        let job = run.spawn_job(&door, &format!("job{n}")).await;
        run.open_todo(&job).await;
        jobs.push(job);
    }
    run.let_settled_passes(2).await;
    run.calm().await;
    let before = started(&run).len();
    run.hold_turn().await;
    for (n, job) in jobs.iter().enumerate() {
        run.report_and_end(job, &format!("report of job{n}")).await;
    }
    run.release_turn(&jobs).await;
    let turns = run.started_by_rupd(before, 1).await;
    assert_eq!(turns.len(), 1, "{turns:#?}");
    let notes = digests(&turns[0]);
    assert_eq!(notes.len(), 1, "one Message, one write: {notes:#?}");
    let held = run.digests().await;
    let body = held
        .iter()
        .filter_map(|m| m["body"].as_str())
        .find(|body| (0..8).all(|n| body.contains(&format!("job{n} is done"))))
        .unwrap_or_else(|| panic!("no one Message holds an entry per Job: {held:#?}"));
    for n in 0..8 {
        let entry = format!("job{n} is done");
        assert_eq!(body.matches(&entry).count(), 1, "job{n} once: {body}");
    }
    assert!(
        !body.contains("last: report of"),
        "no summary the Door already holds: {body}"
    );
}

fn turns_with(run: &Run, tag: &str) -> Vec<Vec<String>> {
    super::dtc3_one_turn::rupd_turns(run)
        .into_iter()
        .filter(|turn| turn.iter().any(|e| e.contains(tag)))
        .collect()
}

async fn job_stops_again(run: &Run) -> Job {
    run.let_settled_pass().await;
    let door = run.as_door().await;
    let job = run.spawn_job(&door, "job0").await;
    run.open_todo(&job).await;
    wait(|| !turns_with(run, "[stopped]").is_empty()).await;
    run.calm().await;
    run.signal(&job.id, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;
    run.signal(&job.id, json!({"hook_event_name":"Stop"})).await;
    tokio::time::timeout(Duration::from_secs(40), async {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        while run.stored("[stopped]").await.len() < 2 {
            run.user
                .request("todo.create", json!({"title":"pass"}))
                .await
                .unwrap();
            tick.tick().await;
        }
    })
    .await
    .expect("the second stop note is stored");
    run.calm().await;
    job
}

#[tokio::test]
async fn dtc6_wake_ended_stalled_and_notes_still_start_a_turn_at_once() {
    let run = Run::start_live().await;
    let job = job_stops_again(&run).await;
    let stopped = turns_with(&run, "[stopped]").len();
    let before = started(&run).len();
    run.report_and_end(&job, "report of job0").await;
    let at = std::time::Instant::now();
    wait(|| started(&run).len() > before).await;
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}", at.elapsed());
    wait(|| turns_with(&run, "[stopped]").len() > stopped).await;
    run.calm().await;
    let before = turns_with(&run, "[wake]").len();
    super::dtc2_quiet_notes::door_waits_on_child(&run).await;
    let at = std::time::Instant::now();
    wait(|| turns_with(&run, "[wake]").len() > before).await;
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}", at.elapsed());
    run.calm().await;
    run.user
        .request(
            "message.send",
            json!({"to":run.door,"kind":"note","body":"ping"}),
        )
        .await
        .unwrap();
    let at = std::time::Instant::now();
    wait(|| written(&run.dir.path().join("config"), "ping")).await;
    assert!(at.elapsed() < Duration::from_secs(2), "{:?}", at.elapsed());
}

#[tokio::test]
async fn ax13312c_idle_to_done_writes_no_note() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let door = run.as_door().await;
    let job = run.spawn_job(&door, "job0").await;
    run.compared().await;
    run.signal(&job.id, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;
    run.signal(&job.id, json!({"hook_event_name":"Stop"})).await;
    run.compared().await;
    run.user
        .request("agent.stop", json!({"id":job.id}))
        .await
        .unwrap();
    wait(|| {
        latest_snapshot(run.dir.path()).is_some_and(|v| {
            v["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["id"] == job.id && n["status"]["kind"] == "done")
        })
    })
    .await;
    run.compared().await;
    let stored = run.digests().await;
    assert!(
        !stored
            .iter()
            .any(|m| m["body"].as_str().unwrap().contains("job0 is done")),
        "{stored:#?}"
    );
}

async fn told_count(run: &Run, needle: &str) -> usize {
    run.digests()
        .await
        .iter()
        .filter(|m| m["body"].as_str().unwrap().contains(needle))
        .count()
}

#[tokio::test]
async fn ax13312c_a_finished_child_wakes_its_door_once() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let door = run.as_door().await;
    let job = run.spawn_job(&door, "job0").await;
    run.open_todo(&job).await;
    run.let_settled_passes(2).await;
    run.calm().await;
    let before = started(&run).len();
    run.report_and_end(&job, "report of job0").await;
    let turns = run.started_by_rupd(before, 1).await;
    assert_eq!(turns.len(), 1, "{turns:#?}");
    run.compared().await;
    run.calm().await;
    let notes = told_count(&run, "job0 is done").await;
    assert_eq!(notes, 1, "{:#?}", run.digests().await);
    let turns = started(&run).len();
    run.let_settled_passes(2).await;
    run.compared().await;
    run.calm().await;
    assert_eq!(told_count(&run, "job0 is done").await, notes);
    assert_eq!(started(&run).len(), turns);
}

#[tokio::test]
async fn ax13312c_a_later_question_still_wakes() {
    let run = Run::start_live().await;
    run.let_settled_pass().await;
    let door = run.as_door().await;
    let job = run.spawn_job(&door, "job0").await;
    run.open_todo(&job).await;
    run.let_settled_passes(2).await;
    run.calm().await;
    job.client
        .request(
            "message.send",
            json!({"to":run.door,"kind":"note","body":"report of job0"}),
        )
        .await
        .unwrap();
    run.signal(&job.id, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;
    run.signal(&job.id, json!({"hook_event_name":"Stop"})).await;
    run.compared().await;
    run.calm().await;
    let before = told_count(&run, "job0").await;
    run.signal(
        &job.id,
        json!({"hook_event_name":"PermissionRequest","tool_name":"AskUserQuestion"}),
    )
    .await;
    wait(|| {
        latest_snapshot(run.dir.path()).is_some_and(|v| {
            v["nodes"]
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["id"] == job.id && n["status"]["kind"] == "needs-you")
        })
    })
    .await;
    run.compared().await;
    run.calm().await;
    assert!(
        told_count(&run, "job0").await > before,
        "{:#?}",
        run.digests().await
    );
}

impl Run {
    fn heard(&self, body: &str) -> usize {
        let projects = self.dir.path().join("config/projects");
        std::fs::read_dir(projects)
            .into_iter()
            .flatten()
            .flatten()
            .flat_map(|p| std::fs::read_dir(p.path()).into_iter().flatten().flatten())
            .filter(|f| f.path().extension().is_some_and(|e| e == "jsonl"))
            .filter_map(|f| std::fs::read_to_string(f.path()).ok())
            .filter(|written| written.contains(DOOR_PROMPT))
            .map(|written| super::user_turns_with(&written, body))
            .sum()
    }

    async fn ask(&self, job: &Job, body: &str) {
        job.client
            .request(
                "message.send",
                json!({"to":self.door,"kind":"question","body":body}),
            )
            .await
            .unwrap();
    }

    async fn asked_and_told(&self, body: &str) -> Job {
        self.let_settled_pass().await;
        let door = self.as_door().await;
        let job = self.spawn_job(&door, "job0").await;
        self.open_todo(&job).await;
        self.calm().await;
        self.ask(&job, body).await;
        wait(|| self.heard(body) == 1).await;
        self.calm().await;
        job
    }
}

#[tokio::test]
async fn ax13312d_a_told_question_is_not_written_again() {
    let run = Run::start_live().await;
    let job = run.asked_and_told("which branch?").await;
    let before = started(&run).len();
    let digests = run.digests().await.len();
    run.user
        .request("todo.create", json!({"title":"pass"}))
        .await
        .unwrap();
    run.signal(&job.id, json!({"hook_event_name":"UserPromptSubmit"}))
        .await;
    run.compared().await;
    run.calm().await;
    assert_eq!(started(&run).len(), before, "a turn started");
    assert_eq!(run.digests().await.len(), digests, "a digest was written");
    assert_eq!(run.heard("which branch?"), 1);
}

#[tokio::test]
async fn ax13312d_a_different_question_still_wakes() {
    let run = Run::start_live().await;
    let job = run.asked_and_told("which branch?").await;
    run.ask(&job, "which remote?").await;
    wait(|| run.heard("which remote?") == 1).await;
    run.calm().await;
    assert_eq!(run.heard("which branch?"), 1);
}
