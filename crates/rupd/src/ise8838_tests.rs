#![allow(clippy::disallowed_methods)]
use super::*;
use crate::auto_tests::{call, door};
use crate::tests::daemon_with_launcher;
use std::time::Duration;

const CONVERSATION: &str = "00000000-0000-4000-8000-000000008838";

fn launcher(project: &Path) -> agents::claude_code::Launcher {
    use std::os::unix::fs::PermissionsExt;
    let fake = project.join("fake-claude");
    std::fs::write(
        &fake,
        format!("#!/bin/sh\nif [ \"$1\" = --version ]; then echo '2.1.300 (Claude Code)'; exit 0; fi\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\n\
         echo \"$$ $(pwd) $*\" >> {dir}/launches\nprintf '❯ '\nsleep 300 &\necho $! >> {dir}/children\nwait\n",
            dir = project.display()),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = project.join("rup");
    std::fs::write(&rup, "").unwrap();
    agents::claude_code::Launcher::new(
        fake.to_str().unwrap(),
        project.join("claude.json"),
        rup,
        None,
    )
}

fn alive(pid: &str) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        !stat
            .rsplit(')')
            .next()
            .unwrap_or("")
            .trim_start()
            .starts_with('Z')
    })
}

async fn as_agent(daemon: &Daemon, id: &str, method: &str, params: Value) -> Value {
    let (events, _) = mpsc::unbounded_channel();
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: Actor {
            kind: contracts::ActorKind::Agent,
            id: id.into(),
            parent: None,
        },
        peer: None,
        peer_key: None,
        events,
        output: None,
    };
    let line = json!({"id":1,"method":method,"params":params}).to_string();
    let response = daemon
        .dispatch(&mut conn, &line, None)
        .await
        .unwrap()
        .into_value()
        .unwrap();
    assert!(response.get("error").is_none(), "{response}");
    response["result"].clone()
}

async fn until(what: &str, mut holds: impl FnMut() -> bool) {
    let begun = std::time::Instant::now();
    while !holds() {
        assert!(begun.elapsed() < Duration::from_secs(10), "{what}");
        tokio::task::yield_now().await;
    }
}

async fn pending_order(daemon: &Daemon, job: &str) -> u64 {
    let begun = std::time::Instant::now();
    loop {
        let list = call(daemon, "message.list", json!({"to":job})).await;
        let pending = list
            .as_array()
            .unwrap()
            .iter()
            .find(|message| message["status"] == "pending");
        if let Some(message) = pending {
            return message["id"].as_u64().unwrap();
        }
        assert!(
            begun.elapsed() < Duration::from_secs(10),
            "the Job's order is never pending: {list}"
        );
        tokio::task::yield_now().await;
    }
}

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(String::from)
        .collect()
}

#[tokio::test]
async fn ise8838f_a_reported_job_leaves_no_process_and_resumes_the_same_conversation() {
    let project = tempfile::tempdir().unwrap();
    let daemon = daemon_with_launcher(
        project.path(),
        &project.path().join("data"),
        launcher(project.path()),
    );
    let door = door(&daemon).await;
    let job = as_agent(
        &daemon,
        &door,
        "agent.spawn",
        json!({"name":"job","parent":door,"cwd":project.path(),"role":"job",
            "order":{"kind":"work","ask":"ask","limits":[]}}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let launches = project.path().join("launches");
    let children = project.path().join("children");
    until("the fake started", || {
        lines(&launches).len() == 2 && lines(&children).len() == 2
    })
    .await;
    let first = lines(&launches).remove(1);
    let pid = first.split(' ').next().unwrap().to_owned();
    let child = lines(&children).remove(1);

    let saved = project.path().join("projects").join(
        first
            .split(' ')
            .nth(1)
            .unwrap()
            .replace(|c: char| !c.is_ascii_alphanumeric(), "-"),
    );
    std::fs::create_dir_all(&saved).unwrap();
    std::fs::write(saved.join(format!("{CONVERSATION}.jsonl")), "").unwrap();
    let tree = call(&daemon, "rail.tree", Value::Null).await;
    let attempt = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == job)
        .unwrap()["attempt"]
        .to_string();
    call(
        &daemon,
        "agent.signal",
        json!({"id":job,"attempt":attempt.trim_matches('"'),"payload":
            {"hook_event_name":"SessionStart","session_id":CONVERSATION,"source":"startup"}}),
    )
    .await;
    tokio::time::pause();
    tokio::time::advance(agents::CHANNEL_DEADLINE + Duration::from_secs(1)).await;
    tokio::time::resume();
    let order = pending_order(&daemon, &job).await;
    daemon
        .sender
        .get()
        .unwrap()
        .confirm_inbox(&job, &[order.try_into().unwrap()]);
    for event in ["UserPromptSubmit", "Stop"] {
        call(
            &daemon,
            "agent.signal",
            json!({"id":job,"attempt":attempt.trim_matches('"'),"payload":{"hook_event_name":event}}),
        )
        .await;
    }
    daemon
        .sender
        .get()
        .unwrap()
        .record_result(reported(&job, attempt.trim_matches('"')))
        .unwrap();

    let mut watch = agents::IdleWatch::default();
    assert!(daemon.sleep_quiet_agents(&mut watch).await.is_empty());
    tokio::time::pause();
    tokio::time::advance(agents::QUIET_TIMES.reported_job + Duration::from_secs(1)).await;
    tokio::time::resume();
    assert_eq!(
        daemon.sleep_quiet_agents(&mut watch).await,
        std::slice::from_ref(&job)
    );
    until("no process of the Job is left", || {
        !alive(&pid) && !alive(&child)
    })
    .await;

    let resume = call(&daemon, "agent.resume", json!({"id":job}));
    let start = async {
        until("the fake started again", || lines(&launches).len() == 3).await;
        let tree = call(&daemon, "rail.tree", Value::Null).await;
        let attempt = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == job)
            .unwrap()["attempt"]
            .as_str()
            .unwrap()
            .to_owned();
        call(
            &daemon,
            "agent.signal",
            json!({"id":job,"attempt":attempt,"payload":
                {"hook_event_name":"SessionStart","session_id":CONVERSATION,"source":"resume"}}),
        )
        .await;
    };
    tokio::join!(resume, start);
    let second = lines(&launches).remove(2);
    assert!(
        second.contains(&format!("--resume {CONVERSATION}")),
        "{second}"
    );
    assert_eq!(
        first.split(' ').nth(1),
        second.split(' ').nth(1),
        "same folder"
    );
    let tree = call(&daemon, "rail.tree", Value::Null).await;
    let rows = tree
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["kind"] == "agent")
        .count();
    assert_eq!(rows, 1, "{tree}");
}

fn reported(agent: &str, attempt: &str) -> contracts::message::ResultReport {
    serde_json::from_value(json!({
        "order_revision": null, "report": "", "attempt": attempt, "home": null,
        "author": {"kind":"agent","id":agent,"parent":null},
        "request": {"project":"p","id":agent,"key":"k","delivery":"1",
            "target":{"id":"t","revision":"1"},"output":{"project":"p","id":"d"},
            "result":"done","next":"","state":"reported",
            "check":{"kind":"unsupported","source":"s"}},
        "instruction": {"revision":"1","agent":agent,"workstream":null,"kind":"message","message":1,"text":"t"},
        "publication": {"project":"p","id":"d","maker":{"kind":"agent","id":agent,"parent":null},
            "maker_name":"m","home":null,"title":"t","published_at":0,
            "target":{"kind":"file","path":"x","revision":1,"length":1,"sha256":"s"}},
    }))
    .unwrap()
}
