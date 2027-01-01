use std::sync::Arc;
use std::time::Duration;

use agents::{IdleWatch, QUIET_TIMES};
use contracts::EventData;
use contracts::agent::EndedBy;
use rpc::RpcError;
use serde_json::json;
use tokio::time::Instant;

use crate::common::{Fixture, until_file, until_holds};
use crate::resume::CONVERSATION;

fn reported(attempt: String) -> impl Fn(&str) -> Result<Vec<String>, RpcError> {
    move |_| Ok(vec![attempt.clone()])
}

pub(crate) fn alive(pid: &str) -> bool {
    let state = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", pid])
        .output();
    let state = String::from_utf8(state.unwrap().stdout).unwrap();
    !state.trim().is_empty() && !state.starts_with('Z')
}

pub(crate) async fn idle_job(f: &Fixture, role: &str) -> (String, String) {
    let door = f.spawn(None, None).await.unwrap().base.id;
    until_file(&f.dir.path().join("pid")).await;
    std::fs::remove_file(f.dir.path().join("pid")).unwrap();
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: door,
        parent: None,
    };
    let params = json!({"cwd": f.dir.path(), "role": role,
        "order": {"kind": "work", "ask": "ask", "limits": []}});
    let node = rpc::Module::call(&f.agents, &ctx, "agent.spawn", params)
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    let pid = until_file(&f.dir.path().join("pid"))
        .await
        .trim()
        .to_owned();
    std::fs::remove_file(f.dir.path().join("pid")).unwrap();
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    let attempt = f.attempt(&id).await;
    for event in ["UserPromptSubmit", "Stop"] {
        f.signal_payload(&id, &attempt, json!({"hook_event_name": event}))
            .await
            .unwrap();
    }
    (id, pid)
}

pub(crate) async fn pass(f: &Fixture, watch: &mut IdleWatch, id: &str, at: Instant) -> Vec<String> {
    let attempt = f.attempt(id).await;
    f.agents
        .sleep_quiet_agents(watch, at, reported(attempt), |_| async { Ok(false) })
        .await
        .unwrap()
}

#[tokio::test]
async fn ise8838a_a_reported_idle_job_ends_after_ten_minutes() {
    let mut f = Fixture::running("printf '❯ '; echo $$ > pid; sleep 300");
    let (id, pid) = idle_job(&f, "job").await;
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());

    assert!(pass(&f, &mut watch, &id, t0).await.is_empty());
    let just_short = t0 + QUIET_TIMES.reported_job - Duration::from_secs(1);
    assert!(pass(&f, &mut watch, &id, just_short).await.is_empty());
    assert!(alive(&pid));

    assert_eq!(
        pass(&f, &mut watch, &id, t0 + QUIET_TIMES.reported_job).await,
        std::slice::from_ref(&id)
    );
    until_holds("the session process ends", || !alive(&pid)).await;
    let end = loop {
        let event = f.events.recv().await.unwrap();
        if let EventData::AgentStatus(status) = event.data
            && let Some(end) = status.end
        {
            break end;
        }
    };
    assert_eq!(end.ended_by, EndedBy::Asleep);
}

#[tokio::test]
async fn sw11629b_a_background_task_makes_the_row_and_digest_working_and_holds_the_idle_end() {
    let f = Fixture::running("printf '❯ '; echo $$ > pid; sleep 300");
    let (id, pid) = idle_job(&f, "job").await;
    let attempt = f.attempt(&id).await;
    let signal = |event: &'static str| {
        let (f, id, attempt) = (&f, id.clone(), attempt.clone());
        async move {
            f.signal_payload(
                &id,
                &attempt,
                json!({"hook_event_name": event, "agent_id": "bg1"}),
            )
            .await
            .unwrap();
        }
    };
    let kind = || async {
        let node = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
        node.status().unwrap().kind
    };
    signal("UserPromptSubmit").await;
    signal("SubagentStart").await;
    signal("Stop").await;
    assert_eq!(kind().await, contracts::Kind::Working);
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());
    for at in [t0, t0 + QUIET_TIMES.reported_job * 2] {
        assert!(pass(&f, &mut watch, &id, at).await.is_empty());
    }
    assert!(alive(&pid));

    signal("SubagentStop").await;
    assert_eq!(kind().await, contracts::Kind::Idle);
    let t1 = t0 + QUIET_TIMES.reported_job * 2;
    assert!(pass(&f, &mut watch, &id, t1).await.is_empty());
    assert_eq!(
        pass(&f, &mut watch, &id, t1 + QUIET_TIMES.reported_job).await,
        std::slice::from_ref(&id)
    );
}

#[tokio::test]
async fn ise8838b_a_session_in_use_is_kept() {
    let t0 = Instant::now();

    let f = Fixture::running("stty -echo; printf '❯ '; echo $$ > pid; sleep 300");
    let (job, pid) = idle_job(&f, "job").await;
    let terminal = f.tree().await.into_iter().find(|n| n.id == job).unwrap();
    let terminal = terminal.terminal_id().unwrap().to_owned();
    let (mut watch, earlier) = (IdleWatch::default(), t0 - Duration::from_secs(540));
    pass(&f, &mut watch, &job, earlier).await;
    f.terminals.write_user(&terminal, b"x").await.unwrap();
    let after = earlier + QUIET_TIMES.reported_job + Duration::from_secs(1);
    assert!(pass(&f, &mut watch, &job, after).await.is_empty());
    assert!(alive(&pid), "(a) typed into 9 minutes ago");
    let later = Instant::now() + QUIET_TIMES.reported_job + Duration::from_secs(1);
    assert_eq!(
        pass(&f, &mut watch, &job, later).await,
        std::slice::from_ref(&job),
        "typing only defers"
    );

    let f = Fixture::running("printf '❯ '; echo $$ > pid; sleep 300");
    let (job, pid) = idle_job(&f, "job").await;
    let attempt = f.attempt(&job).await;
    f.call(
        "agent.signal",
        json!({"id": job, "attempt": attempt, "payload": {"hook_event_name": "UserPromptSubmit"}}),
    )
    .await
    .unwrap();
    let mut watch = IdleWatch::default();
    pass(&f, &mut watch, &job, t0).await;
    pass(&f, &mut watch, &job, t0 + QUIET_TIMES.reported_job * 2).await;
    assert!(alive(&pid), "(b) a working Job");

    let f = Fixture::running("echo $$ > pid; printf '│ > half a sentence'; sleep 300");
    let (job, pid) = idle_job(&f, "job").await;
    let terminal = f.tree().await.into_iter().find(|n| n.id == job).unwrap();
    let terminal = terminal.terminal_id().unwrap().to_owned();
    until_holds("the draft is on screen", || {
        f.terminals
            .read_screen(&terminal, None)
            .is_ok_and(|screen| screen.lines.join("\n").contains("half a sentence"))
    })
    .await;
    let mut watch = IdleWatch::default();
    pass(&f, &mut watch, &job, t0).await;
    pass(&f, &mut watch, &job, t0 + QUIET_TIMES.reported_job * 2).await;
    assert!(alive(&pid), "(b) unsent input in the prompt");
}

#[tokio::test]
async fn ise8838c_an_idle_ended_job_resumes_the_same_conversation() {
    let f = Fixture::running("printf '❯ '; echo \"$PWD $@\" >> argv.txt; echo $$ > pid; sleep 300");
    let (id, _) = idle_job(&f, "job").await;
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());
    pass(&f, &mut watch, &id, t0).await;
    pass(&f, &mut watch, &id, t0 + QUIET_TIMES.reported_job).await;

    let tree = f.tree().await;
    let node = tree.iter().find(|n| n.id == id).unwrap();
    assert!(node.can_resume());
    assert!(node.terminal_id().is_none());
    let before = tree.len();

    let f = Arc::new(f);
    let old = node.attempt().unwrap();
    let resuming = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    resuming.await.unwrap().unwrap();

    assert_eq!(f.tree().await.len(), before);
    let argv = until_file(&f.dir.path().join("argv.txt")).await;
    let launches: Vec<_> = argv.lines().collect();
    let cwd = |line: &str| line.split_whitespace().next().unwrap().to_owned();
    until_holds("the Job's second launch", || {
        let text = std::fs::read_to_string(f.dir.path().join("argv.txt")).unwrap_or_default();
        text.lines().count() == 3
    })
    .await;
    let argv = std::fs::read_to_string(f.dir.path().join("argv.txt")).unwrap();
    let second = argv.lines().nth(2).expect("the Job's second launch");
    assert!(
        second.contains(&format!("--resume {CONVERSATION}")),
        "{argv}"
    );
    assert_eq!(cwd(second), cwd(launches[1]));
}

pub(crate) async fn owned_terminal(f: &Fixture, job: &str) -> (String, String) {
    let opened = f
        .terminals
        .spawn_owned(
            contracts::terminal::SpawnParams {
                cwd: f.dir.path().to_string_lossy().into_owned(),
                command: Some(vec![
                    "sh".into(),
                    "-c".into(),
                    "echo $$ > owned_pid; sleep 300".into(),
                ]),
                env: Default::default(),
                unset: Vec::new(),
                cols: 80,
                rows: 24,
                machine: None,
            },
            job,
        )
        .await
        .unwrap();
    let pid = until_file(&f.dir.path().join("owned_pid"))
        .await
        .trim()
        .to_owned();
    std::fs::remove_file(f.dir.path().join("owned_pid")).unwrap();
    (opened.id, pid)
}

#[tokio::test]
async fn ise8838e_an_ended_agent_closes_the_terminals_it_owns() {
    let f = Fixture::running("printf '❯ '; echo $$ > pid; sleep 300");
    let (job, _) = idle_job(&f, "job").await;
    let (_, owned) = owned_terminal(&f, &job).await;
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());
    pass(&f, &mut watch, &job, t0).await;
    pass(&f, &mut watch, &job, t0 + QUIET_TIMES.reported_job).await;
    until_holds("the owned Terminal's program ends", || !alive(&owned)).await;
}

#[tokio::test]
async fn ise8838e_a_terminal_the_user_typed_into_stays() {
    let f = Fixture::running("printf '❯ '; echo $$ > pid; sleep 300");
    let (job, pid) = idle_job(&f, "job").await;
    let (terminal, owned) = owned_terminal(&f, &job).await;
    f.terminals.write_user(&terminal, b"x").await.unwrap();
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());
    pass(&f, &mut watch, &job, t0).await;
    pass(&f, &mut watch, &job, t0 + QUIET_TIMES.reported_job).await;
    until_holds("the session ends", || !alive(&pid)).await;
    assert!(alive(&owned), "the typed-into Terminal stays");
}

#[tokio::test]
async fn ise8838d_an_idle_end_is_still_named_after_the_daemon_restarts() {
    let mut f = Fixture::running("printf '❯ '; echo $$ > pid; sleep 300");
    let (id, _) = idle_job(&f, "job").await;
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());
    pass(&f, &mut watch, &id, t0).await;
    pass(&f, &mut watch, &id, t0 + QUIET_TIMES.reported_job).await;
    crate::a8473e::end_of(&mut f, &id).await;

    let tree = f.reopen().tree().await;
    let node = tree.iter().find(|n| n.id == id).unwrap();
    assert_eq!(node.door().unwrap().ended_by, Some(EndedBy::Asleep));
}

#[tokio::test]
async fn ise8838e_an_agent_that_exits_by_itself_closes_the_terminals_it_owns() {
    let f = Fixture::running("echo $$ > pid; until [ -e quit ]; do sleep 0.02; done");
    let (job, _) = idle_job(&f, "job").await;
    let (_, owned) = owned_terminal(&f, &job).await;
    std::fs::write(f.dir.path().join("quit"), "").unwrap();
    until_holds("the owned Terminal closes", || !alive(&owned)).await;
}

#[tokio::test]
async fn ise8870a_a_user_prompt_to_an_idle_ended_job_resumes_it() {
    let f = Fixture::running(
        "printf '❯ '; echo \"$PWD $@\" >> argv.txt; echo $$ > pid; stty raw -echo; \
         printf '\\033]0;\\342\\234\\263 Claude Code\\007'; exec cat >> typed",
    );
    let (id, _) = idle_job(&f, "job").await;
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());
    pass(&f, &mut watch, &id, t0).await;
    pass(&f, &mut watch, &id, t0 + QUIET_TIMES.reported_job).await;
    let tree = f.tree().await;
    let before = tree.len();
    let old = tree.iter().find(|n| n.id == id).unwrap().attempt().unwrap();

    std::fs::remove_file(f.dir.path().join("typed")).ok();
    let f = Arc::new(f);
    let call = crate::steer::steer(&f, &id, "carry on");
    f.until_attempt_changed(&id, &old).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();

    let text = crate::steer::paste("carry on");
    let typed = crate::steer::until_typed(&f, text.len()).await;
    assert_eq!(typed, text);
    crate::steer::signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();

    assert_eq!(f.tree().await.len(), before);
    let argv = std::fs::read_to_string(f.dir.path().join("argv.txt")).unwrap();
    assert!(
        argv.lines()
            .any(|l| l.contains(&format!("--resume {CONVERSATION}"))),
        "{argv}"
    );
}
