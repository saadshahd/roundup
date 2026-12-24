#[path = "support/in_process.rs"]
mod in_process;

use crate::child_run;
use base64::{Engine, engine::general_purpose::STANDARD};
use in_process::Served;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};

async fn start(project: &Path, clock: &Arc<AtomicI64>) -> Served {
    let clock = Arc::clone(clock);
    let claude = "while read line; do printf '%s\\n' \"$line\" >> typed.log; done\n";
    Served::start(project, claude, move || clock.load(Ordering::SeqCst)).await
}

async fn first_delivery(run: &Served, child: &str) -> Value {
    let instructions = run
        .client
        .request("agent.instructions", json!({"id":child}))
        .await
        .unwrap();
    instructions["deliveries"][0].clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn u7951a_a_restart_before_session_start_still_bounds_the_first_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let clock = Arc::new(AtomicI64::new(1_000));
    let first = start(project, &clock).await;
    let door = first.workstream("Ship").await;
    let spawner = first.as_agent(&door).await;
    let child = spawner
        .request(
            "agent.spawn",
            json!({"name":"child","parent":door,"cwd":project,"engine":"claude-code","role":"job","prompt":"Do it.","order":{"kind":"work","ask":"Do it.","limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(first_delivery(&first, &child).await["state"], "prepared");

    first.server.abort();
    drop(first);
    clock.fetch_add(61_000, Ordering::SeqCst);
    let second = start(project, &clock).await;
    second.daemon.reattach_owners().await.unwrap();

    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut delivery = first_delivery(&second, &child).await;
    for _ in 0..100 {
        if delivery["state"] == "uncertain" {
            break;
        }
        tick.tick().await;
        delivery = first_delivery(&second, &child).await;
    }
    assert_eq!(delivery["state"], "uncertain");
    assert!(delivery["cause"].as_str().is_some_and(|c| !c.is_empty()));
}

async fn until<T, F: std::future::Future<Output = Option<T>>>(
    what: &str,
    mut holds: impl FnMut() -> F,
) -> T {
    tokio::time::timeout(child_run::BOUND, async {
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        loop {
            tick.tick().await;
            if let Some(found) = holds().await {
                return found;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what} within {:?}", child_run::BOUND))
}

async fn status(client: &Client, node: &Value) -> Value {
    let tree = client.request("rail.tree", ()).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|each| each["id"] == node["id"])
        .unwrap()["status"]
        .clone()
}

async fn spawn(client: &Client, cwd: &Path, name: &str, prompt: &str) -> Value {
    client
        .request(
            "agent.spawn",
            json!({"name":name,"cwd":cwd,"prompt":prompt,"engine":"claude-code"}),
        )
        .await
        .unwrap()
}

async fn signal(client: &Client, node: &Value, payload: Value) {
    client
        .request(
            "agent.signal",
            json!({"id":node["id"],"attempt":node["attempt"],"payload":payload}),
        )
        .await
        .unwrap();
}

async fn until_silent_idle(run: &Served, clock: &AtomicI64, node: &Value) {
    clock.fetch_add(61_000, Ordering::SeqCst);
    until("the silent child idle", || async {
        (status(&run.client, node).await["kind"] == "idle").then_some(())
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571b_a_silent_starting_child_becomes_idle_after_the_bound() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let clock = Arc::new(AtomicI64::new(1_000));
    let run = start(project, &clock).await;
    let silent = spawn(&run.client, project, "silent", "Do the thing").await;
    let heard = spawn(&run.client, project, "heard", "Do the other thing").await;
    signal(
        &run.client,
        &heard,
        json!({"hook_event_name":"SessionStart","source":"startup"}),
    )
    .await;
    assert_eq!(status(&run.client, &silent).await["label"], "starting");

    until_silent_idle(&run, &clock, &silent).await;
    let delivery = first_delivery(&run, silent["id"].as_str().unwrap()).await;
    assert_eq!(delivery["state"], "uncertain");
    assert!(delivery["cause"].as_str().is_some_and(|c| !c.is_empty()));
    assert_ne!(status(&run.client, &heard).await["kind"], "idle");
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571b_agent_prompt_reaches_a_child_that_was_silent() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let clock = Arc::new(AtomicI64::new(1_000));
    let run = start(project, &clock).await;
    let silent = spawn(&run.client, project, "silent", "Do the thing").await;
    until_silent_idle(&run, &clock, &silent).await;

    let id = silent["id"].clone();
    let prompted = {
        let socket = project.join("rupd.sock");
        tokio::spawn(async move {
            let user = Client::connect(&socket).await.unwrap();
            user.request("agent.prompt", json!({"id":id,"text":"again please"}))
                .await
        })
    };
    until("the prompt typed into the silent child", || async {
        std::fs::read_to_string(project.join("typed.log"))
            .is_ok_and(|typed| typed.contains("again please"))
            .then_some(())
    })
    .await;
    signal(
        &run.client,
        &silent,
        json!({"hook_event_name":"UserPromptSubmit","prompt":"again please"}),
    )
    .await;
    prompted.await.unwrap().unwrap();
    let typed = std::fs::read_to_string(project.join("typed.log")).unwrap();
    assert!(!typed.contains("Do the thing"), "{typed:?}");
}

fn idle_claude(project: &Path) {
    let path = project.join("claude");
    let mut fake = std::fs::read_to_string(&path).unwrap();
    for (from, to) in [
        (
            "        hook('PostToolUse', {'transcript_path': transcript})\n        hook('Stop', {'transcript_path': transcript})\n",
            "",
        ),
        (
            "hook('Stop', {})\nprint('READY', flush=True)",
            "print('READY', flush=True)",
        ),
        (
            "        print('SUBMITTED', flush=True)",
            "        open('submitted-' + agent + '.log', 'a').write(text.replace('\\n', ' ') + '\\n')\n        print('SUBMITTED', flush=True)",
        ),
        (
            "print('\\033]0;✳ Ready\\007', flush=True)\nsettings",
            "settings",
        ),
        (
            "if not os.path.isfile('missing-session-start'):",
            "if os.path.isfile('question'):\n    print('Do you trust this directory? (y/n)', flush=True)\n    answer = b''\n    while not answer.endswith(b'\\r'): answer += os.read(0, 1)\n    open('answer-' + agent + '.log', 'w').write(answer.decode())\nwhile os.path.isfile('hold-session-start') and not os.path.isfile('start-' + agent): time.sleep(0.02)\nprint('\\033]0;✳ Ready\\007', flush=True)\nif not os.path.isfile('missing-session-start'):",
        ),
    ] {
        assert_eq!(fake.matches(from).count(), 1, "the fake changed: {from:?}");
        fake = fake.replace(from, to);
    }
    std::fs::write(path, fake).unwrap();
    std::fs::write(project.join("order-submit"), "").unwrap();
    std::fs::write(project.join("first-note-grace-ms"), "200").unwrap();
}

fn late_claude(project: &Path) {
    idle_claude(project);
    std::fs::write(project.join("first-note-grace-ms"), "600").unwrap();
    let path = project.join("claude");
    let mut fake = std::fs::read_to_string(&path).unwrap();
    for (from, to) in [
        (
            "        seen.add(msg['msg_id'])\n",
            "        seen.add(msg['msg_id'])\n        time.sleep(0.5)\n        hook('UserPromptSubmit', {'prompt': line})\n        open('submitted-' + agent + '.log', 'a').write(line.replace('\\n', ' ') + '\\n')\n        loaded.set()\n",
        ),
        (
            "threading.Thread(target=watch, daemon=True).start()\n",
            "loaded = threading.Event()\ndef load():\n    n = 0\n    while not loaded.is_set():\n        n += 1\n        print('\\033]0;✳ Loading %d\\007' % n, flush=True)\n        time.sleep(0.05)\nthreading.Thread(target=load, daemon=True).start()\nthreading.Thread(target=watch, daemon=True).start()\n",
        ),
    ] {
        assert_eq!(fake.matches(from).count(), 1, "the fake changed: {from:?}");
        fake = fake.replace(from, to);
    }
    std::fs::write(path, fake).unwrap();
}

fn quiet_claude(project: &Path) {
    idle_claude(project);
    std::fs::write(project.join("first-note-grace-ms"), "600").unwrap();
    let path = project.join("claude");
    let mut fake = std::fs::read_to_string(&path).unwrap();
    for (from, to) in [
        (
            "        seen.add(msg['msg_id'])\n",
            "        seen.add(msg['msg_id'])\n        open(transcript, 'a').write(json.dumps({'type': 'queue-operation', 'operation': 'enqueue', 'content': msg['message']['content']}) + '\\n')\n        time.sleep(1.0)\n        hook('UserPromptSubmit', {'prompt': line})\n        open('submitted-' + agent + '.log', 'a').write(line.replace('\\n', ' ') + '\\n')\n",
        ),
        (
            "hook('SessionStart', {'session_id'",
            "hook('SessionStart', {'transcript_path': os.path.join(os.getcwd(), 'transcript-' + settings['hooks']['Stop'][0]['hooks'][0]['command'].split()[-1].strip(\"'\") + '.jsonl'), 'session_id'",
        ),
    ] {
        assert_eq!(fake.matches(from).count(), 1, "the fake changed: {from:?}");
        fake = fake.replace(from, to);
    }
    std::fs::write(path, fake).unwrap();
}

fn deaf_until_its_first_turn(project: &Path) {
    idle_claude(project);
    std::fs::write(project.join("channel-deadline-ms"), "100").unwrap();
    let path = project.join("claude");
    let mut fake = std::fs::read_to_string(&path).unwrap();
    for (from, to) in [
        (
            "        seen.add(msg['msg_id'])\n",
            "        seen.add(msg['msg_id'])\n        open('submitted-' + agent + '.log', 'a').write(line.replace('\\n', ' ') + '\\n')\n",
        ),
        (
            "json.dump({'sessionId'",
            "def listen(): json.dump({'sessionId'",
        ),
        (
            "        hook('Stop', {})\n",
            "        listen()\n        hook('Stop', {})\n",
        ),
    ] {
        assert_eq!(fake.matches(from).count(), 1, "the fake changed: {from:?}");
        fake = fake.replace(from, to);
    }
    std::fs::write(path, fake).unwrap();
}

fn submitted(run: &child_run::Run, node: &Value) -> Vec<String> {
    let path = run
        .dir
        .path()
        .join(format!("submitted-{}.log", node["id"].as_str().unwrap()));
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

async fn delivery(run: &child_run::Run, node: &Value) -> Value {
    run.user
        .request("agent.instructions", json!({"id":node["id"]}))
        .await
        .unwrap()["deliveries"][0]
        .clone()
}

async fn one_turn(run: &child_run::Run, node: &Value, prompt: &str) {
    let turned = tokio::time::timeout(child_run::BOUND, async {
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        while submitted(run, node).is_empty() {
            tick.tick().await;
        }
    })
    .await;
    if turned.is_err() {
        let screen = screen(run, node).await;
        let tail: String = screen
            .chars()
            .rev()
            .take(300)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        panic!(
            "no turn of {} within {:?}; status {}; delivery {}; screen tail {tail:?}",
            node["id"],
            child_run::BOUND,
            status(&run.user, node).await,
            delivery(run, node).await
        );
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    let turns = submitted(run, node);
    assert_eq!(turns.len(), 1, "{turns:?}");
    assert!(turns[0].contains(prompt), "{turns:?}");
    assert_eq!(delivery(run, node).await["state"], "submitted");
}

async fn screen(run: &child_run::Run, node: &Value) -> String {
    run.user
        .request("terminal.read", json!({"id":node["terminal_id"],"after":0}))
        .await
        .unwrap()["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571a_an_idle_child_starts_a_turn_from_its_first_prompt() {
    let run = child_run::Run::start_with(idle_claude).await;
    let node = spawn(&run.user, run.dir.path(), "idle", "Do the thing").await;
    one_turn(&run, &node, "Do the thing").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571c_seven_spawns_in_a_row_each_deliver_their_first_prompt() {
    let run = child_run::Run::start_with(idle_claude).await;
    let project = run.dir.path();
    std::fs::write(project.join("hold-session-start"), "").unwrap();
    let mut nodes = Vec::new();
    for n in 0..7 {
        nodes.push(
            spawn(
                &run.user,
                project,
                &format!("kid{n}"),
                &format!("prompt number {n}"),
            )
            .await,
        );
    }
    for node in nodes.iter().rev() {
        std::fs::write(
            project.join(format!("start-{}", node["id"].as_str().unwrap())),
            "",
        )
        .unwrap();
        until(&format!("the session of {}", node["id"]), || async {
            screen(&run, node).await.contains("READY").then_some(())
        })
        .await;
    }
    for (n, node) in nodes.iter().enumerate() {
        one_turn(&run, node, &format!("prompt number {n}")).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571d_a_prompt_held_behind_a_vendor_question_is_delivered_after_it_is_answered() {
    let run = child_run::Run::start_with(idle_claude).await;
    let project = run.dir.path();
    std::fs::write(project.join("question"), "").unwrap();
    let node = spawn(&run.user, project, "asked", "Do the thing").await;
    until("the vendor question", || async {
        screen(&run, &node)
            .await
            .contains("Do you trust this directory")
            .then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(700)).await;
    let answer = project.join(format!("answer-{}.log", node["id"].as_str().unwrap()));
    assert!(!answer.exists());
    assert!(submitted(&run, &node).is_empty());
    run.user
        .request(
            "terminal.write",
            json!({"id":node["terminal_id"],"data":STANDARD.encode(b"y\r")}),
        )
        .await
        .unwrap();
    one_turn(&run, &node, "Do the thing").await;
    assert_eq!(std::fs::read_to_string(answer).unwrap(), "y\r");
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571e_a_note_read_after_the_grace_takes_one_turn() {
    let run = child_run::Run::start_with(late_claude).await;
    let node = spawn(&run.user, run.dir.path(), "late", "Do the thing").await;
    tokio::time::sleep(Duration::from_secs(3)).await;
    one_turn(&run, &node, "Do the thing").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571e_a_quiet_agent_holding_the_note_takes_one_turn() {
    let run = child_run::Run::start_with(quiet_claude).await;
    let node = spawn(&run.user, run.dir.path(), "quiet", "Do the thing").await;
    one_turn(&run, &node, "Do the thing").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571e_a_held_note_whose_text_was_typed_is_not_written_later() {
    let run = child_run::Run::start_with(deaf_until_its_first_turn).await;
    let node = spawn(&run.user, run.dir.path(), "deaf", "Do the thing").await;
    one_turn(&run, &node, "Do the thing").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn u9571f_a_question_drawn_after_the_bound_is_not_typed_into() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let clock = Arc::new(AtomicI64::new(1_000));
    let run = start(project, &clock).await;
    let fake = project.join("fake-claude");
    std::fs::write(&fake, r####"#!/usr/bin/env python3
import json, os, socket, sys, threading, time
if sys.argv[1:3] == ['plugin', 'test']:
    print('Q11 runtime hook closure: 1 pass'); sys.exit(0)
settings = json.load(open(sys.argv[sys.argv.index('--settings') + 1]))
agent = settings['hooks']['Stop'][0]['hooks'][0]['command'].split()[-1].strip("'")
def flag(name): return sys.argv[sys.argv.index(name) + 1]
sessions = os.path.join(os.getcwd(), 'sessions')
transcript = os.path.join(os.getcwd(), 'transcript-' + agent + '.jsonl')
token = 'peer-token-' + str(os.getpid())
os.makedirs(sessions, exist_ok=True)
server = socket.socket(socket.AF_UNIX)
server.bind(flag('--messaging-socket-path'))
server.listen()
json.dump({'sessionId': '00000000-0000-4000-8000-000000000006', 'pid': os.getpid(), 'messagingSocketPath': flag('--messaging-socket-path'), 'peerProtocol': 1}, open(sessions + '/%d.json' % os.getpid(), 'w'))
json.dump({'peerToken': token}, open(sessions + '/%d.abc.key' % os.getpid(), 'w'))
seen = set()
def take(conn):
    try:
        lines = conn.makefile()
        if json.loads(lines.readline()).get('token') != token: return
        for line in lines:
            msg = json.loads(line)
            if msg['msg_id'] in seen: continue
            seen.add(msg['msg_id'])
            with open('received.jsonl', 'a') as out: out.write(line)
            with open(transcript, 'a') as out: out.write(json.dumps({'type': 'user', 'origin': {'kind': 'peer', 'from': msg['from'], 'msg_id': msg['msg_id']}}) + '\n')
    except BaseException: pass
def watch():
    while True:
        conn, _ = server.accept()
        threading.Thread(target=take, args=(conn,), daemon=True).start()
threading.Thread(target=watch, daemon=True).start()
while not os.path.isfile('ask'): time.sleep(0.05)
print('Adding a new directory:\n /tmp/extra\n\nIs this a directory you created or one you trust?', flush=True)
while not os.path.isfile('clear'): time.sleep(0.05)
print('\033[2J\033[H> ready', flush=True)
while True:
    data = sys.stdin.readline()
    if not data: break
    open('typed.log', 'a').write(data)
"####).unwrap();
    let silent = spawn(&run.client, project, "silent", "Do the thing").await;
    until_silent_idle(&run, &clock, &silent).await;
    assert_eq!(
        first_delivery(&run, silent["id"].as_str().unwrap()).await["state"],
        "uncertain"
    );

    std::fs::write(project.join("ask"), "").unwrap();
    until("the question needs-you", || async {
        (status(&run.client, &silent).await["kind"] == "needs-you").then_some(())
    })
    .await;
    let id = silent["id"].clone();
    let socket = project.join("rupd.sock");
    let prompted = tokio::spawn(async move {
        let user = Client::connect(&socket).await.unwrap();
        user.request("agent.prompt", json!({"id":id,"text":"again please"}))
            .await
    });
    tokio::time::sleep(Duration::from_millis(700)).await;
    let typed = project.join("typed.log");
    let received = project.join("received.jsonl");
    assert!(!typed.exists());
    assert!(!received.exists());
    assert_eq!(
        first_delivery(&run, silent["id"].as_str().unwrap()).await["state"],
        "uncertain"
    );

    std::fs::write(project.join("clear"), "").unwrap();
    signal(
        &run.client,
        &silent,
        json!({"hook_event_name":"SessionStart","source":"startup"}),
    )
    .await;
    until("the prompt delivered once", || async {
        std::fs::read_to_string(&received)
            .unwrap_or_default()
            .contains("again please")
            .then_some(())
    })
    .await;
    let transcript = project.join("transcript-1.jsonl");
    for event in ["PostToolUse", "Stop"] {
        signal(
            &run.client,
            &silent,
            json!({"hook_event_name":event,"transcript_path":transcript}),
        )
        .await;
    }
    assert_eq!(prompted.await.unwrap().unwrap()["waiting"], true);
    until("the Message delivered", || async {
        let messages = run.client.request("message.list", json!({})).await.unwrap();
        (messages[0]["status"] == "delivered").then_some(())
    })
    .await;
    let log = std::fs::read_to_string(&received).unwrap();
    assert_eq!(log.matches("again please").count(), 1, "{log:?}");
    assert!(!typed.exists());
}
