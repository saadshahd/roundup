#![allow(clippy::disallowed_methods)]
use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::Daemon;
use crate::auto_tests::{as_door, call, door};
use crate::settlement::{Settlements, settle_all};
use crate::tests::ask;

const CONVERSATION: &str = "00000000-0000-4000-8000-00000000a517";

fn open(project: &Path) -> Daemon {
    open_with(project, |agents| agents)
}

fn open_with(project: &Path, configure: impl FnOnce(agents::Agents) -> agents::Agents) -> Daemon {
    use std::os::unix::fs::PermissionsExt;
    let fake = project.join("fake-claude");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n--version) echo '2.1.300 (Claude Code)'; exit 0;;\n\
             plugin) echo 'Q11 runtime hook closure: 1 pass'; exit 0;;\nesac\n\
             printf '❯ \\033]0;\\342\\234\\263 Claude Code\\007'\n\
             echo $$ >> {}/launches\nexec sleep 300\n",
            project.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = project.join("rup");
    std::fs::write(&rup, "").unwrap();
    let transcripts = project.join("projects/-fixture");
    std::fs::create_dir_all(&transcripts).unwrap();
    std::fs::write(transcripts.join(format!("{CONVERSATION}.jsonl")), "{}\n").unwrap();
    let launcher = agents::claude_code::Launcher::new(
        fake.to_str().unwrap(),
        project.join("claude.json"),
        rup,
        None,
    );
    let daemon = Daemon::open_stores_idle(project, &project.join("data"), |agents| {
        configure(agents.with_launcher_for_test(launcher))
    })
    .unwrap();
    daemon.sender.get().unwrap().listen();
    daemon
}

fn launches(project: &Path) -> usize {
    std::fs::read_to_string(project.join("launches"))
        .unwrap_or_default()
        .lines()
        .count()
}

async fn listening(daemon: &Daemon) -> tokio::task::JoinSet<()> {
    let (set, first) = listening_after(daemon, std::time::Duration::ZERO);
    first.await;
    set
}

fn listening_after(
    daemon: &Daemon,
    delay: std::time::Duration,
) -> (tokio::task::JoinSet<()>, impl Future<Output = ()>) {
    let (first_turn, mut first) = tokio::sync::mpsc::channel(1);
    let mut set = tokio::task::JoinSet::new();
    let keep = crate::ask_holds::keep(
        daemon.bus.subscribe(),
        std::sync::Arc::clone(&daemon.agents),
        daemon.reader(),
        std::sync::Arc::clone(&daemon.sender),
        daemon.relist.requests(),
        first_turn,
    );
    set.spawn(async move {
        tokio::time::sleep(delay).await;
        keep.await;
    });
    (set, async move {
        first.recv().await;
    })
}

async fn node(daemon: &Daemon, id: &str) -> Value {
    call(daemon, "rail.tree", Value::Null)
        .await
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap()
        .clone()
}

async fn signal(daemon: &Daemon, id: &str, payload: Value) {
    let attempt = node(daemon, id).await["attempt"].clone();
    let params = json!({"id":id,"attempt":attempt,"payload":payload});
    call(daemon, "agent.signal", params).await;
}

async fn session(daemon: &Daemon, id: &str, source: &str) {
    let payload =
        json!({"hook_event_name":"SessionStart","session_id":CONVERSATION,"source":source});
    signal(daemon, id, payload).await;
}

async fn begin(daemon: &Daemon, id: &str, prompt: &str) {
    let payload = json!({"hook_event_name":"UserPromptSubmit","prompt":prompt});
    signal(daemon, id, payload).await;
}

async fn stop(daemon: &Daemon, id: &str) {
    signal(daemon, id, json!({"hook_event_name":"Stop"})).await;
}

async fn quiet(daemon: &Daemon, id: &str) {
    session(daemon, id, "startup").await;
    begin(daemon, id, "go").await;
    stop(daemon, id).await;
}

type Read = Arc<Mutex<Vec<String>>>;

async fn until(what: &str, holds: impl AsyncFn() -> bool) {
    let bound = std::time::Duration::from_secs(10);
    let found = crate::test_support::until_async(bound, what, async || holds().await.then_some(()));
    Box::pin(found).await;
}

async fn pause(ms: u64) {
    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
}

async fn listened(daemon: &Daemon, id: &str, source: &str) -> Read {
    let read = Read::default();
    let agents = &daemon.agents;
    agents.listen_for_test(id, Arc::clone(&read)).await.unwrap();
    session(daemon, id, source).await;
    until("the started program", async || {
        node(daemon, id).await["status"]["label"] != "starting"
    })
    .await;
    as_door(daemon, id, "agent.channelUp", json!({"id":id})).await;
    read
}

async fn woken(daemon: &Daemon, project: &Path, asleep: &Value, started: usize) -> Read {
    let id = asleep["id"].as_str().unwrap();
    until("the wake's launch", async || launches(project) > started).await;
    until("the wake's Attempt", async || {
        node(daemon, id).await["attempt"] != asleep["attempt"]
    })
    .await;
    listened(daemon, id, "resume").await
}

async fn takes(daemon: &Daemon, id: &str, read: &Read, count: usize) -> Vec<String> {
    for at in 0..count {
        until("a Message", async || read.lock().unwrap().len() > at).await;
        let text = read.lock().unwrap()[at].clone();
        let list = call(daemon, "message.list", json!({"to":id})).await;
        let waiting = list.as_array().unwrap().iter().find(|message| {
            message["status"] == "pending" && text.contains(message["body"].as_str().unwrap())
        });
        let waiting = waiting.unwrap_or_else(|| panic!("{text} came again"))["id"].as_u64();
        let messages = daemon.sender.get().unwrap();
        messages.confirm_inbox(id, &[waiting.unwrap().try_into().unwrap()]);
        begin(daemon, id, &text).await;
        stop(daemon, id).await;
    }
    pause(300).await;
    read.lock().unwrap().clone()
}

async fn slept(daemon: &Daemon, id: &str) -> Value {
    daemon.agents.sleep_for_test(id).await.unwrap();
    node(daemon, id).await
}

fn waking(daemon: &Daemon) -> tokio::task::JoinHandle<()> {
    tokio::spawn(daemon.waker().unwrap().run(daemon.bus.subscribe()))
}

fn pass_deadlines(daemon: &Daemon, project: &Path) {
    rusqlite::Connection::open(project.join("data/project.db"))
        .unwrap()
        .execute("UPDATE wakes SET due_at = 1", [])
        .unwrap();
    daemon.wake_notify.notify_one();
}

async fn child(daemon: &Daemon, project: &Path, door: &str, role: &str) -> String {
    let id = spawned(daemon, project, door, role).await;
    quiet(daemon, &id).await;
    id
}

async fn ordered(daemon: &Daemon, project: &Path, door: &str, role: &str) -> String {
    let id = spawned(daemon, project, door, role).await;
    let read = listened(daemon, &id, "startup").await;
    takes(daemon, &id, &read, 1).await;
    id
}

async fn spawned(daemon: &Daemon, project: &Path, door: &str, role: &str) -> String {
    let order = json!({"kind":"work","ask":"ask","limits":[]});
    let params = json!({"cwd":project,"role":role,"order":order});
    let node = as_door(daemon, door, "agent.spawn", params).await;
    node["id"].as_str().unwrap().to_owned()
}

fn kept(node: &Value) -> Value {
    json!([
        node["id"],
        node["status"],
        node["ended_by"],
        node["can_resume"],
        node["waits"],
        node["undelivered"],
        node["worktree"]
    ])
}

#[tokio::test]
async fn asl5_settle_clear_and_sweep_leave_an_asleep_agent() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    let consult = ordered(&daemon, project.path(), &door, "consult").await;
    let busy = ordered(&daemon, project.path(), &door, "job").await;
    begin(&daemon, &busy, "work").await;
    as_door(&daemon, &door, "agent.wake", json!({"ids":[busy]})).await;
    let _listening = listening(&daemon).await;
    for id in [&job, &consult] {
        daemon.agents.sleep_for_test(id).await.unwrap();
    }
    let before = [node(&daemon, &job).await, node(&daemon, &consult).await];
    let waits = node(&daemon, &door).await["waits"].clone();
    assert_eq!(waits.as_array().unwrap().len(), 1);

    let store = Settlements::in_memory().unwrap().without_quiet();
    let reader = daemon.reader();
    let messages = daemon.sender.get().unwrap().clone();
    let state = reader.load_state().await.unwrap();
    settle_all(&reader, &messages, &store, &state).await;
    let cleared = as_door(
        &daemon,
        &door,
        "workstream.clear_finished",
        json!({"id":door,"agents":[job]}),
    )
    .await;

    assert_eq!(cleared["cleared"], json!([]), "{cleared}");
    assert_eq!(node(&daemon, &job).await, before[0]);
    assert_eq!(node(&daemon, &consult).await, before[1]);
    assert_eq!(node(&daemon, &door).await["waits"], waits);
}

#[tokio::test]
async fn asl6_a_restart_keeps_asleep_agents_asleep() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = child(&daemon, project.path(), &door, "job").await;
    let consult = child(&daemon, project.path(), &door, "consult").await;
    let old = child(&daemon, project.path(), &door, "job").await;
    as_door(&daemon, &consult, "agent.wake", json!({"ids":[job]})).await;
    let listeners = listening(&daemon).await;
    call(
        &daemon,
        "message.send",
        json!({"to":job,"kind":"note","body":"later"}),
    )
    .await;
    for id in [&job, &consult, &old, &door] {
        daemon.agents.sleep_for_test(id).await.unwrap();
    }
    let mut before = Vec::new();
    for id in [&job, &consult, &door] {
        before.push(kept(&node(&daemon, id).await));
    }
    let pending = call(&daemon, "message.list", json!({"to":job})).await;
    assert_eq!(pending[0]["status"], "pending", "{pending}");
    let started = launches(project.path());
    drop((listeners, daemon));
    let db = rusqlite::Connection::open(project.path().join("data/project.db")).unwrap();
    db.execute(
        "UPDATE nodes SET run_end = json_remove(json_set(run_end, '$.end.ended_by', 'idle'), '$.status') WHERE id = ?1",
        [&old],
    )
    .unwrap();
    drop(db);

    let daemon = open(project.path());
    let _listening = listening(&daemon).await;

    for (id, before) in [&job, &consult, &door].into_iter().zip(before) {
        assert_eq!(kept(&node(&daemon, id).await), before);
    }
    let old = node(&daemon, &old).await;
    assert_eq!(old["ended_by"], "asleep", "{old}");
    assert_eq!(old["status"]["kind"], "idle", "{old}");
    assert_eq!(old["status"]["label"], agents::ASLEEP, "{old}");
    let after = call(&daemon, "message.list", json!({"to":job})).await;
    assert_eq!(after.as_array().unwrap().len(), 1, "{after}");
    for field in ["id", "body", "status"] {
        assert_eq!(after[0][field], pending[0][field], "{after}");
    }
    assert_eq!(launches(project.path()), started);
}

#[tokio::test]
async fn asl7_a_question_to_an_asleep_door_does_not_need_the_user() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    let _listening = listening(&daemon).await;
    let asleep = slept(&daemon, &door).await;
    let started = launches(project.path());

    begin(&daemon, &job, "go on").await;
    let question = json!({"to":door,"kind":"question","body":"left or right?"});
    let asks = async {
        as_door(&daemon, &job, "message.send", question).await;
        stop(&daemon, &job).await;
        let mut kinds = std::collections::BTreeSet::new();
        for _ in 0..50 {
            let status = node(&daemon, &job).await["status"].clone();
            kinds.insert(status["kind"].as_str().unwrap().to_owned());
            pause(20).await;
        }
        kinds
    };
    let wake = async {
        let read = woken(&daemon, project.path(), &asleep, started).await;
        takes(&daemon, &door, &read, 1).await
    };
    let (kinds, read) = tokio::join!(asks, wake);

    assert_eq!(kinds.into_iter().collect::<Vec<_>>(), ["blocked"]);
    assert_eq!(read.len(), 1, "{read:?}");
    assert!(read[0].contains("left or right?"), "{read:?}");
    assert_eq!(launches(project.path()), started + 1);
}

#[tokio::test]
async fn asl9_a_finished_agent_wakes_an_asleep_waiter() {
    for restarts in [false, true] {
        let project = tempfile::tempdir().unwrap();
        let mut daemon = open(project.path());
        let door = door(&daemon).await;
        quiet(&daemon, &door).await;
        let job = ordered(&daemon, project.path(), &door, "job").await;
        begin(&daemon, &job, "work").await;
        let waiter = ordered(&daemon, project.path(), &door, "consult").await;
        let asked = as_door(&daemon, &waiter, "agent.wake", json!({"ids":[job]})).await;
        assert_eq!(asked["fired"], false, "{asked}");
        let mut asleep = slept(&daemon, &waiter).await;
        let started = launches(project.path());
        if restarts {
            drop(daemon);
            daemon = open(project.path());
            asleep = node(&daemon, &waiter).await;
        }
        let waker = waking(&daemon);
        if !restarts {
            pause(300).await;
            assert_eq!(launches(project.path()), started);
            stop(&daemon, &job).await;
        }

        let read = woken(&daemon, project.path(), &asleep, started).await;
        let read = takes(&daemon, &waiter, &read, 1).await;

        assert_eq!(read.len(), 1, "{read:?}");
        assert!(read[0].contains("[wake]"), "{read:?}");
        assert_eq!(launches(project.path()), started + 1);
        waker.abort();
    }
}

#[tokio::test]
async fn rpw1_rail_tree_lists_the_wait_when_agent_wake_returns() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    begin(&daemon, &job, "work").await;
    let _late = listening_after(&daemon, std::time::Duration::from_millis(500));

    as_door(&daemon, &door, "agent.wake", json!({"ids":[job]})).await;

    let waits = node(&daemon, &door).await["waits"].clone();
    assert_eq!(waits.as_array().map(Vec::len), Some(1), "{waits}");
}

#[tokio::test]
async fn asl9_a_deadline_wakes_an_asleep_waiter() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    begin(&daemon, &job, "work").await;
    let waiter = ordered(&daemon, project.path(), &door, "consult").await;
    as_door(&daemon, &waiter, "agent.wake", json!({"ids":[job]})).await;
    let asleep = slept(&daemon, &waiter).await;
    let started = launches(project.path());
    let waker = waking(&daemon);

    pass_deadlines(&daemon, project.path());
    let read = woken(&daemon, project.path(), &asleep, started).await;
    let read = takes(&daemon, &waiter, &read, 1).await;

    assert_eq!(read.len(), 1, "{read:?}");
    assert!(read[0].contains("deadline"), "{read:?}");
    assert_eq!(launches(project.path()), started + 1);
    waker.abort();
}

#[tokio::test]
async fn asl11_reads_and_edits_start_nothing() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    let todo = call(&daemon, "todo.create", json!({"title":"task","owner":job})).await;
    call(&daemon, "pad.create", json!({"name":"notes","home":door})).await;
    let terminal = node(&daemon, &job).await["terminal_id"].clone();
    let _listening = listening(&daemon).await;
    let asleep = slept(&daemon, &job).await;
    let started = launches(project.path());

    for (method, params) in [
        ("rail.tree", Value::Null),
        ("terminal.screen", json!({"id":terminal})),
        ("terminal.read", json!({"id":terminal,"after":0})),
        ("todo.list", json!({"owner":job})),
        ("todo.update", json!({"id":todo["id"],"title":"retitled"})),
        ("pad.append", json!({"name":"notes","text":"more"})),
    ] {
        let line = json!({"id":1,"method":method,"params":params}).to_string();
        let answer = ask(&daemon, &line).await;
        assert!(answer.get("error").is_none(), "{method}: {answer}");
    }
    pause(300).await;

    assert_eq!(launches(project.path()), started);
    assert_eq!(kept(&node(&daemon, &job).await), kept(&asleep));
}

#[tokio::test]
async fn asl13_wakes_at_once_start_one_program() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    begin(&daemon, &job, "work").await;
    let waiter = ordered(&daemon, project.path(), &door, "consult").await;
    as_door(&daemon, &waiter, "agent.wake", json!({"ids":[job]})).await;
    let asleep = slept(&daemon, &waiter).await;
    let started = launches(project.path());
    let waker = waking(&daemon);

    pass_deadlines(&daemon, project.path());
    let note = |body: &str| json!({"to":waiter,"kind":"note","body":body});
    let (_, _, _, read) = tokio::join!(
        call(&daemon, "agent.resume", json!({"id":waiter})),
        call(&daemon, "message.send", note("from the user")),
        as_door(&daemon, &door, "message.send", note("from the Door")),
        async {
            until("the wake's launch", async || {
                launches(project.path()) > started
            })
            .await;
            pause(500).await;
            let read = woken(&daemon, project.path(), &asleep, started).await;
            takes(&daemon, &waiter, &read, 3).await
        }
    );

    assert_eq!(read.len(), 3, "{read:?}");
    for text in ["from the user", "from the Door", "deadline"] {
        let holding = read.iter().filter(|m| m.contains(text)).count();
        assert_eq!(holding, 1, "{text}: {read:?}");
    }
    assert_eq!(launches(project.path()), started + 1);
    let attempt = |node: &Value| node["attempt"].as_str().unwrap().parse::<u32>().unwrap();
    let after = node(&daemon, &waiter).await;
    assert_eq!(attempt(&after), attempt(&asleep) + 1);
    waker.abort();
}

fn runs(pid: &str) -> bool {
    let probe = std::process::Command::new("kill")
        .args(["-0", pid])
        .output();
    probe.unwrap().status.success()
}

fn result_of(agent: &Value) -> contracts::message::ResultReport {
    let (id, attempt) = (&agent["id"], &agent["attempt"]);
    let maker = json!({"kind":"agent","id":id,"parent":null});
    serde_json::from_value(json!({
        "order_revision": null, "report": "", "attempt": attempt, "home": null, "author": maker,
        "request": {"project":"p","id":id,"key":"k","delivery":"1",
            "target":{"id":"t","revision":"1"},"output":{"project":"p","id":"d"},
            "result":"done","next":"","state":"reported",
            "check":{"kind":"unsupported","source":"s"}},
        "instruction": {"revision":"1","agent":id,"workstream":null,"kind":"message",
            "message":1,"text":"t"},
        "publication": {"project":"p","id":"d","maker":maker,"maker_name":"m","home":null,
            "title":"t","published_at":0,
            "target":{"kind":"file","path":"x","revision":1,"length":1,"sha256":"s"}},
    }))
    .unwrap()
}

async fn elapse(quiet: std::time::Duration) {
    tokio::time::pause();
    tokio::time::advance(quiet + std::time::Duration::from_secs(1)).await;
    tokio::time::resume();
}

#[tokio::test]
async fn asl18_a_door_sleeps_through_a_job_and_wakes_on_its_report() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    let job_pid = std::fs::read_to_string(project.path().join("launches")).unwrap();
    let job_pid = job_pid.lines().last().unwrap();
    begin(&daemon, &job, "work").await;
    as_door(&daemon, &door, "agent.wake", json!({"ids":[job]})).await;
    let _listening = listening(&daemon).await;
    until("the Door's wait", async || {
        node(&daemon, &door).await["status"]["kind"] == "blocked"
    })
    .await;
    let waker = waking(&daemon);
    let rows = async || {
        let tree = call(&daemon, "rail.tree", Value::Null).await;
        let rows = tree.as_array().unwrap().iter().map(|n| n["id"].clone());
        rows.collect::<Vec<_>>()
    };
    let before = rows().await;
    let started = launches(project.path());
    let mut watch = agents::IdleWatch::default();
    assert!(daemon.sleep_quiet_agents(&mut watch).await.is_empty());

    elapse(agents::QUIET_TIMES.blocked).await;
    let slept = daemon.sleep_quiet_agents(&mut watch).await;

    assert_eq!(slept, std::slice::from_ref(&door));
    let asleep = node(&daemon, &door).await;
    assert_eq!(asleep["ended_by"], "asleep", "{asleep}");
    assert_eq!(node(&daemon, &job).await["status"]["kind"], "working");
    assert_eq!(launches(project.path()), started);

    let report = result_of(&node(&daemon, &job).await);
    let messages = daemon.sender.get().unwrap();
    messages.record_result(report).unwrap();
    stop(&daemon, &job).await;
    let read = woken(&daemon, project.path(), &asleep, started).await;
    let read = takes(&daemon, &door, &read, 1).await;

    let wakes = read.iter().filter(|text| text.contains("[wake]")).count();
    assert_eq!(wakes, 1, "{read:?}");
    assert_eq!(launches(project.path()), started + 1);
    let awake = node(&daemon, &door).await;
    assert_eq!(awake["conversation"], asleep["conversation"]);

    assert!(daemon.sleep_quiet_agents(&mut watch).await.is_empty());
    assert!(runs(job_pid));
    elapse(agents::QUIET_TIMES.reported_job).await;
    let slept = daemon.sleep_quiet_agents(&mut watch).await;

    assert_eq!(slept, std::slice::from_ref(&job));
    assert!(!runs(job_pid), "{job_pid} still runs");
    assert_eq!(node(&daemon, &job).await["ended_by"], "asleep");
    assert_eq!(rows().await, before);
    waker.abort();
}

#[tokio::test]
async fn asl14_a_failed_wake_keeps_agent_and_messages() {
    tokio::join!(Box::pin(failed_wake(false)), Box::pin(failed_wake(true)));
}

async fn failed_wake(silent: bool) {
    let bound = std::time::Duration::from_secs(3);
    let project = tempfile::tempdir().unwrap();
    let reopen = || open_with(project.path(), |agents| agents.with_resume_ack_bound(bound));
    let mut daemon = reopen();
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = ordered(&daemon, project.path(), &door, "job").await;
    let mut asleep = slept(&daemon, &job).await;
    if silent {
        drop(daemon);
        daemon = reopen();
        asleep = node(&daemon, &job).await;
    }
    let started = launches(project.path());
    let fake = project.path().join("fake-claude");
    let away = project.path().join("away");
    if !silent {
        std::fs::rename(&fake, &away).unwrap();
    }

    let note = json!({"to":job,"kind":"note","body":"carry on"});
    as_door(&daemon, &door, "message.send", note).await;
    let line = json!({"id":1,"method":"agent.resume","params":{"id":job}}).to_string();
    let answer = ask(&daemon, &line).await;
    let cause = answer["error"]["message"].as_str().unwrap_or_default();
    let expected = if silent {
        "SessionStart"
    } else {
        "fake-claude"
    };
    assert!(cause.contains(expected), "{answer}");
    pause(500).await;
    let tried = launches(project.path());
    assert_eq!(tried, started + usize::from(silent));
    let after = node(&daemon, &job).await;
    assert_eq!(after["status"], asleep["status"], "{after}");
    assert_eq!(after["ended_by"], "asleep", "{after}");
    assert_eq!(after["can_resume"], true, "{after}");
    let pending = call(&daemon, "message.list", json!({"to":job})).await;
    let pending = pending.as_array().unwrap().last().unwrap();
    assert_eq!(pending["status"], "pending", "{pending}");
    if silent {
        let pids = std::fs::read_to_string(project.path().join("launches")).unwrap();
        let pid = pids.lines().last().unwrap();
        assert!(!runs(pid), "{pid} still runs");
    } else {
        std::fs::rename(&away, &fake).unwrap();
    }

    let resume = json!({"id":job});
    let (_, read) = tokio::join!(call(&daemon, "agent.resume", resume), async {
        let read = woken(&daemon, project.path(), &after, tried).await;
        takes(&daemon, &job, &read, 1).await
    });
    assert_eq!(read.len(), 1, "{read:?}");
    assert!(read[0].contains("carry on"), "{read:?}");
}
