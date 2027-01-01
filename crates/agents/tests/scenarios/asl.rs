use std::sync::{Arc, Mutex};
use std::time::Duration;

use agents::{ASLEEP, IdleWatch, QUIET_TIMES, TYPED_RECENTLY};
use contracts::agent::{EndedBy, RailNode, Wait, WaitKind};
use contracts::{EventData, Kind};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::common::{Fixture, until_file, until_holds};
use crate::ise8838::{alive, idle_job, owned_terminal, pass};
use crate::resume::{CONVERSATION, agent_ctx};
use crate::steer::{paste, read, signal, steer, typed, until_typed, verbatim};

const PROGRAM: &str = "echo kept line; printf '❯ '; echo $$ > pid; exec sleep 300";

async fn node(f: &Fixture, id: &str) -> RailNode {
    f.tree().await.into_iter().find(|n| n.id == id).unwrap()
}

async fn idle_door(f: &Fixture) -> String {
    let id = f.workstream("ship", None).await;
    f.call("rail.startDoor", json!({"id": id})).await.unwrap();
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    let attempt = f.attempt(&id).await;
    for event in ["UserPromptSubmit", "Stop"] {
        f.signal_payload(&id, &attempt, json!({"hook_event_name": event}))
            .await
            .unwrap();
    }
    id
}

fn unmoved(node: &RailNode) -> Vec<Value> {
    let node = serde_json::to_value(node).unwrap();
    [
        "/name",
        "/order",
        "/parent",
        "/worktree",
        "/attempt",
        "/conversation",
        "/has_conversation",
        "/waits",
        "/status/kind",
        "/status/finished",
    ]
    .map(|kept| node.pointer(kept).cloned().unwrap_or_default())
    .into()
}

async fn ends(f: &mut Fixture, id: &str) -> (usize, usize) {
    let (mut statuses, mut completions) = (0, 0);
    while let Ok(event) = tokio::time::timeout(Duration::from_millis(300), f.events.recv()).await {
        match event.unwrap().data {
            EventData::AgentStatus(status) if status.id == id => {
                assert!(!status.ended);
                assert_eq!(status.status.label, ASLEEP);
                statuses += 1;
            }
            EventData::AgentCompleted(_) => completions += 1,
            _ => {}
        }
    }
    (statuses, completions)
}

#[tokio::test]
async fn asl5_a_sleep_keeps_the_agent_and_its_kind() {
    for role in ["job", "consult", "door"] {
        let mut f = Fixture::running(PROGRAM);
        let id = match role {
            "door" => idle_door(&f).await,
            role => idle_job(&f, role).await.0,
        };
        let wait = Wait {
            id: "wake:1".into(),
            kind: WaitKind::Wake,
            name: "builder".into(),
            command: None,
            endable: true,
            since: Some(1),
        };
        f.agents.set_waits([(id.clone(), 1)].into()).await;
        f.agents
            .set_listed_waits([(id.clone(), vec![wait])].into())
            .await;
        let awake = node(&f, &id).await;
        f.events = f.bus.subscribe();

        f.agents.sleep_for_test(&id).await.unwrap();

        assert_eq!(ends(&mut f, &id).await, (1, 0), "{role}");
        let asleep = node(&f, &id).await;
        assert_eq!(unmoved(&asleep), unmoved(&awake), "{role}");
        assert_eq!(awake.status().unwrap().kind, Kind::Blocked);
        let status = asleep.status().unwrap();
        assert_eq!(status.label, ASLEEP);
        assert!(status.since >= awake.status().unwrap().since);
        let door = asleep.door().unwrap();
        assert_eq!(door.ended_by, Some(EndedBy::Asleep));
        assert!(door.can_resume);
        assert_eq!(door.terminal_id, None);
        assert_eq!(door.waits.len(), 2);
    }
}

#[tokio::test]
async fn asl16_the_kept_output_outlives_the_program() {
    let f = Fixture::running(PROGRAM);
    let (id, _) = idle_job(&f, "job").await;
    f.agents.sleep_for_test(&id).await.unwrap();

    let kept = node(&f, &id).await.door().unwrap().kept_terminal.clone();
    let screen = f.terminals.read_screen(&kept.unwrap(), None).unwrap();
    assert!(format!("{screen:?}").contains("kept line"));

    let f = f.reopen();
    assert_eq!(node(&f, &id).await.door().unwrap().kept_terminal, None);
}

const SLEPT: &str =
    "roundup slept your idle program; the user did not interrupt you. Go on with your order.";

const PROMPTED: &str = "stty raw isig -echo; echo \"$PWD $@\" >> argv; echo $$ > pid; \
     printf '❯ \\033]0;\\342\\234\\263 Claude Code\\007'; exec cat >> typed";

const SLOW_TO_END: &str = "stty raw isig -echo; echo \"$PWD $@\" >> argv; echo $$ > pid; \
     trap 'echo asked > asked; until [ -e go ]; do sleep 0.02; done; exit 0' INT; \
     printf '❯ \\033]0;\\342\\234\\263 Claude Code\\007'; \
     exec 3<&0; cat >> typed <&3 & while :; do sleep 0.02; done";

fn launches(f: &Fixture) -> usize {
    read(&f.dir.path().join("argv")).lines().count()
}

async fn acknowledged(f: &Fixture, id: &str, old: &str, launched: usize) {
    f.until_attempt_changed(id, old).await;
    until_holds("the wake's launch", || launches(f) == launched).await;
    f.session_start(id, CONVERSATION, "resume").await.unwrap();
}

#[tokio::test]
async fn asl8_a_prompt_wakes_and_is_typed_once() {
    for (by_user, text, expected) in [
        (true, "carry on", paste("carry on")),
        (true, "/compact", verbatim("/compact")),
        (false, "carry on", paste(&format!("{SLEPT}\ncarry on"))),
    ] {
        let f = Arc::new(Fixture::running(PROMPTED));
        let id = idle_job(&f, "job").await.0;
        let (old, rows) = (f.attempt(&id).await, f.tree().await.len());
        f.agents.sleep_for_test(&id).await.unwrap();
        std::fs::remove_file(typed(&f)).ok();
        let before = launches(&f);

        let call = if by_user {
            steer(&f, &id, text)
        } else {
            let door = f.tree().await[0].id.clone();
            let (f, id, ctx) = (Arc::clone(&f), id.clone(), agent_ctx(&f, &door));
            tokio::spawn(async move {
                let params = json!({"id": id, "text": text});
                rpc::Module::call(&f.agents, &ctx, "agent.prompt", params).await
            })
        };
        acknowledged(&f, &id, &old, before + 1).await;
        until_typed(&f, expected.len()).await;
        signal(&f, &id, "UserPromptSubmit").await;
        call.await.unwrap().unwrap();

        assert_eq!(read(&typed(&f)), expected);
        assert_eq!(launches(&f), before + 1);
        assert_eq!(f.tree().await.len(), rows);
    }
}

#[tokio::test]
async fn asl10_wake_resumes_without_a_turn() {
    for waiting in [false, true] {
        let f = Arc::new(Fixture::running(PROMPTED));
        let id = idle_job(&f, "job").await.0;
        if waiting {
            f.agents.set_waits([(id.clone(), 1)].into()).await;
        }
        let kind = node(&f, &id).await.status().unwrap().kind;
        f.agents.sleep_for_test(&id).await.unwrap();
        std::fs::remove_file(typed(&f)).ok();
        let slept = node(&f, &id).await.status().unwrap().since;
        let old = f.attempt(&id).await;
        let notes = f.inbox().len();

        let waking = {
            let (f, id) = (Arc::clone(&f), id.clone());
            tokio::spawn(async move { f.resume(&id).await })
        };
        acknowledged(&f, &id, &old, 3).await;
        waking.await.unwrap().unwrap();

        let awake = node(&f, &id).await;
        let status = awake.status().unwrap();
        assert_eq!(status.kind, kind);
        assert_ne!(status.label, ASLEEP);
        assert!(status.since >= slept);
        assert_eq!(awake.door().unwrap().ended_by, None);
        let argv = read(&f.dir.path().join("argv"));
        let wake = argv.lines().last().unwrap();
        assert!(wake.contains(&format!("--resume {CONVERSATION}")), "{wake}");
        assert!(!argv.contains(SLEPT), "{argv}");
        assert_eq!(f.inbox().len(), notes);
        assert_eq!(read(&typed(&f)), "");
    }
}

#[tokio::test]
async fn asl4_input_racing_the_sleep_is_never_lost() {
    for input in ["key", "steer", "message"] {
        let f = Arc::new(Fixture::running(PROMPTED));
        let id = idle_job(&f, "job").await.0;
        let attempt = f.attempt(&id).await;
        let chosen = f.agents.rest_for_test(&id).await.unwrap();
        let steered = match input {
            "key" => {
                let terminal = node(&f, &id).await.terminal_id().unwrap().to_owned();
                f.terminals.write_user(&terminal, b"x").await.unwrap();
                None
            }
            "message" => {
                f.agents.listen_for_test(&id, Arc::default()).await.unwrap();
                f.agents.inbox_write(&id, &[note()]).await.unwrap();
                None
            }
            _ => {
                let steered = steer(&f, &id, "carry on");
                until_typed(&f, paste("carry on").len()).await;
                Some(steered)
            }
        };

        assert!(
            f.agents.sleep_from_for_test(&id, chosen).await.is_err(),
            "{input}"
        );

        if let Some(steered) = steered {
            signal(&f, &id, "UserPromptSubmit").await;
            steered.await.unwrap().unwrap();
        }
        let node = node(&f, &id).await;
        assert_ne!(node.status().unwrap().label, ASLEEP);
        assert_eq!(node.attempt().map(String::from), Some(attempt));
    }
    for message in [false, true] {
        let f = Arc::new(Fixture::running(SLOW_TO_END));
        let id = idle_job(&f, "job").await.0;
        let (old, notes) = (f.attempt(&id).await, Arc::<Mutex<Vec<String>>>::default());
        f.agents
            .listen_for_test(&id, Arc::clone(&notes))
            .await
            .unwrap();
        let sleeping = {
            let (f, id) = (Arc::clone(&f), id.clone());
            tokio::spawn(async move { f.agents.sleep_for_test(&id).await })
        };
        until_file(&f.dir.path().join("asked")).await;
        let mut waking = if message {
            let refused = f.agents.inbox_write(&id, &[note()]).await;
            assert_eq!(refused, Err(contracts::agent::Inbox::Missing));
            let (f, id) = (Arc::clone(&f), id.clone());
            tokio::spawn(async move { f.call("agent.resume", json!({"id": id})).await })
        } else {
            steer(&f, &id, "carry on")
        };
        let early = tokio::time::timeout(Duration::from_millis(100), &mut waking).await;
        assert!(early.is_err());
        assert_eq!(f.attempt(&id).await, old);
        assert_eq!(read(&typed(&f)), "");

        std::fs::write(f.dir.path().join("go"), "").unwrap();
        sleeping.await.unwrap().unwrap();
        acknowledged(&f, &id, &old, 3).await;
        f.agents
            .listen_for_test(&id, Arc::clone(&notes))
            .await
            .unwrap();
        let expected = paste("carry on");
        if message {
            waking.await.unwrap().unwrap();
            f.agents.inbox_write(&id, &[note()]).await.unwrap();
            until_holds("the Message", || !notes.lock().unwrap().is_empty()).await;
            assert_eq!(notes.lock().unwrap().len(), 1);
            assert_eq!(read(&typed(&f)), "");
        } else {
            until_typed(&f, expected.len()).await;
            signal(&f, &id, "UserPromptSubmit").await;
            waking.await.unwrap().unwrap();
            assert_eq!(read(&typed(&f)), expected);
            assert!(notes.lock().unwrap().is_empty());
        }
        assert_eq!(launches(&f), 3);
    }
}

fn note() -> agents::claude_code::inbox::Entry {
    agents::claude_code::inbox::Entry {
        id: 1,
        kind: contracts::message::MessageKind::Note,
        from: contracts::Actor::daemon().id,
        text: "carry on".into(),
        one_line: true,
    }
}

const SECOND: Duration = Duration::from_secs(1);

const WITH_CHILDREN: &str = "printf '❯ '; sleep 300 & echo $! > ${0%/*}/children; \
     sh -c 'exec sleep 300' rup mcp & echo $! >> ${0%/*}/children; echo $$ > pid; wait";

fn pids(f: &Fixture) -> Vec<String> {
    let children = read(&f.dir.path().join("children"));
    children.lines().map(String::from).collect()
}

async fn turn(f: &Fixture, id: &str) {
    signal(f, id, "UserPromptSubmit").await;
    signal(f, id, "Stop").await;
}

async fn user_started(f: &Fixture) -> String {
    let id = f.spawn(None, None).await.unwrap().base.id;
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    turn(f, &id).await;
    id
}

async fn idle_mode(f: &Fixture) -> String {
    let id = idle_job(f, "consult").await.0;
    let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
    db.execute(
        "UPDATE nodes SET role = NULL, opening_prompt = 'review the diff' WHERE id = ?1",
        [&id],
    )
    .unwrap();
    id
}

async fn sleeps(f: &Fixture, watch: &mut IdleWatch, at: Instant, reported: bool) -> Vec<String> {
    let attempts = move |_: &str| {
        Ok(if reported {
            vec!["1".into()]
        } else {
            Vec::new()
        })
    };
    f.agents
        .sleep_quiet_agents(watch, at, attempts, |_| async { Ok(false) })
        .await
        .unwrap()
}

async fn sleeps_at(who: &str, quiet: Duration) {
    let f = Fixture::running(WITH_CHILDREN);
    let id = match who {
        "blocked Door" | "Door" => idle_door(&f).await,
        "Consult" => idle_job(&f, "consult").await.0,
        "Mode" => idle_mode(&f).await,
        "user's Agent" => user_started(&f).await,
        _ => idle_job(&f, "job").await.0,
    };
    until_holds("the children", || pids(&f).len() == 2).await;
    let mut programs = pids(&f);
    let terminal = node(&f, &id).await.terminal_id().unwrap().to_owned();
    programs.push(f.terminals.program_pid(&terminal).unwrap().to_string());
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());

    assert!(sleeps(&f, &mut watch, t0, false).await.is_empty(), "{who}");
    let reports = who == "reported Job";
    if who == "blocked Door" {
        f.agents.set_waits([(id.clone(), 1)].into()).await;
    }
    let early = sleeps(&f, &mut watch, t0 + quiet - SECOND, reports).await;
    assert!(early.is_empty(), "{who}");
    assert!(programs.iter().all(|pid| alive(pid)), "{who}");

    let slept = sleeps(&f, &mut watch, t0 + quiet, reports).await;
    assert_eq!(slept, std::slice::from_ref(&id), "{who}");
    let ended_by = node(&f, &id).await.door().unwrap().ended_by;
    assert_eq!(ended_by, Some(EndedBy::Asleep), "{who}");
    let gone = || !programs.iter().any(|pid| alive(pid));
    until_holds("no program is left", gone).await;
}

#[tokio::test]
async fn asl1_each_agent_sleeps_at_its_own_time() {
    let cases = [
        ("blocked Door", 30),
        ("reported Job", 10),
        ("Open Job", 30),
        ("Consult", 30),
        ("Mode", 30),
        ("Door", 90),
        ("user's Agent", 90),
    ];
    let each = cases.map(|(who, minutes)| sleeps_at(who, Duration::from_secs(minutes * 60)));
    each.into_iter().collect::<JoinSet<_>>().join_all().await;
}

const PAUSED: &str = "stty raw isig -echo; until [ -e shown ]; do sleep 0.02; done; cat shown; \
     echo $$ > pid; until [ -e redraw ]; do sleep 0.02; done; cat redraw; exec sleep 300";

async fn asleep_once(
    f: &Fixture,
    case: &str,
    id: &str,
    quiet: Duration,
    clear: impl AsyncFnOnce(),
) {
    let terminal = node(f, id).await.terminal_id().unwrap().to_owned();
    let pid = f.terminals.program_pid(&terminal).unwrap().to_string();
    let (mut watch, t0) = (IdleWatch::default(), Instant::now() - TYPED_RECENTLY / 2);
    pass(f, &mut watch, id, t0).await;
    let past = t0 + quiet + SECOND;
    assert!(pass(f, &mut watch, id, past).await.is_empty(), "{case}");
    assert!(alive(&pid), "{case}");

    clear().await;
    pass(f, &mut watch, id, past + SECOND).await;
    let slept = pass(f, &mut watch, id, past + quiet + SECOND * 2).await;
    assert_eq!(slept, [id], "{case}");
    assert!(!alive(&pid), "{case}");
}

async fn held_by_a_signal(case: &str, held: &str, cleared: &str) {
    let f = Fixture::running(PROMPTED);
    let id = idle_job(&f, "job").await.0;
    let attempt = f.attempt(&id).await;
    let tell = async |event: &str| {
        let payload = json!({"hook_event_name": event, "agent_id": "bg1"});
        f.signal_payload(&id, &attempt, payload).await.unwrap();
    };
    signal(&f, &id, "UserPromptSubmit").await;
    tell(held).await;
    if held == "SubagentStart" {
        signal(&f, &id, "Stop").await;
    }
    asleep_once(&f, case, &id, QUIET_TIMES.reported_job, async || {
        tell(cleared).await;
        signal(&f, &id, "Stop").await;
    })
    .await;
}

async fn held_by_the_prompt_line(case: &str, shown: &str) {
    let f = Fixture::running(PAUSED);
    std::fs::write(f.dir.path().join("shown"), shown).unwrap();
    let id = idle_job(&f, "job").await.0;
    let terminal = node(&f, &id).await.terminal_id().unwrap().to_owned();
    let screen = || f.terminals.read_screen(&terminal, None).unwrap().lines;
    until_holds("the text", || screen().concat().contains(shown)).await;
    asleep_once(&f, case, &id, QUIET_TIMES.reported_job, async || {
        std::fs::write(f.dir.path().join("redraw"), "\r\x1b[K❯ ").unwrap();
        until_holds("the empty prompt", || screen().concat().trim() == "❯").await;
    })
    .await;
}

async fn held_by_the_users_keys(case: &str, beside: bool) {
    let f = Fixture::running(PROMPTED);
    let id = idle_job(&f, "job").await.0;
    let terminal = if beside {
        owned_terminal(&f, &id).await.0
    } else {
        node(&f, &id).await.terminal_id().unwrap().to_owned()
    };
    f.terminals.write_user(&terminal, b"x").await.unwrap();
    asleep_once(&f, case, &id, QUIET_TIMES.reported_job, async || {}).await;
}

async fn held_by_a_steer() {
    let f = Arc::new(Fixture::running(PROMPTED));
    let id = idle_job(&f, "job").await.0;
    let steered = steer(&f, &id, "carry on");
    until_typed(&f, paste("carry on").len()).await;
    let quiet = QUIET_TIMES.reported_job;
    asleep_once(&f, "(f) a Steer", &id, quiet, async || {
        turn(&f, &id).await;
        steered.await.unwrap().unwrap();
    })
    .await;
}

async fn held_by_a_first_prompt() {
    let f = Fixture::running(PROMPTED);
    let id = f.spawn(None, Some("go")).await.unwrap().base.id;
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    f.until_inbox(1).await;
    let quiet = QUIET_TIMES.standing;
    asleep_once(&f, "(f) a first prompt", &id, quiet, async || {
        turn(&f, &id).await;
    })
    .await;
}

async fn held_by_no_conversation() {
    let f = Fixture::running(PROMPTED);
    let id = f.spawn(None, None).await.unwrap().base.id;
    turn(&f, &id).await;
    let quiet = QUIET_TIMES.standing;
    asleep_once(&f, "(g) no conversation", &id, quiet, async || {
        f.session_start(&id, CONVERSATION, "startup").await.unwrap();
        turn(&f, &id).await;
    })
    .await;
}

#[tokio::test]
async fn asl2_an_agent_in_use_stays_awake() {
    tokio::join!(
        held_by_a_signal("(a) a background Agent", "SubagentStart", "SubagentStop"),
        held_by_a_signal("(b) needs-you", "PermissionRequest", "Stop"),
        held_by_a_signal("(b) an error", "StopFailure", "UserPromptSubmit"),
        held_by_the_prompt_line("(c) unsent text", "❯ half a sentence"),
        held_by_the_prompt_line("(c) no prompt line", "a menu"),
        held_by_the_users_keys("(d) typed in its Terminal", false),
        held_by_the_users_keys("(e) typed beside it", true),
        held_by_a_steer(),
        held_by_a_first_prompt(),
        held_by_no_conversation(),
    );
}

#[tokio::test]
async fn asl2_a_message_on_its_way_keeps_it_awake_and_an_agents_write_does_not() {
    let f = Fixture::running(PROMPTED);
    let (id, pid) = idle_job(&f, "job").await;
    let terminal = node(&f, &id).await.terminal_id().unwrap().to_owned();
    f.terminals.write(&terminal, b"x").await.unwrap();
    let (mut watch, t0) = (IdleWatch::default(), Instant::now());
    let due = t0 + QUIET_TIMES.reported_job;
    for at in [t0, due] {
        let attempts = |_: &str| Ok(vec!["1".into()]);
        let coming = |_| async { Ok(true) };
        let slept = f
            .agents
            .sleep_quiet_agents(&mut watch, at, attempts, coming);
        assert!(slept.await.unwrap().is_empty());
    }
    assert!(alive(&pid));
    assert_eq!(pass(&f, &mut watch, &id, due).await, [id]);
}

#[tokio::test]
async fn asl3_other_engines_stay_awake() {
    for (column, other) in [
        ("engine", "agy"),
        ("engine", "opencode"),
        ("engine", "codex"),
        ("machine", "atlas"),
    ] {
        let f = Fixture::running(PROGRAM);
        let (id, pid) = idle_job(&f, "job").await;
        let set = |value: Option<&str>| {
            let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
            let update = format!("UPDATE nodes SET {column} = ?1 WHERE id = ?2");
            db.execute(&update, rusqlite::params![value, id]).unwrap();
        };
        set(Some(other));
        let (mut watch, t0) = (IdleWatch::default(), Instant::now());
        let later = t0 + Duration::from_secs(2 * 60 * 60);
        for at in [t0, later] {
            assert!(pass(&f, &mut watch, &id, at).await.is_empty(), "{other}");
        }
        assert!(alive(&pid), "{other}");

        set(None);
        let slept = pass(&f, &mut watch, &id, later).await;
        assert_eq!(slept, std::slice::from_ref(&id), "{other}");
    }
}
