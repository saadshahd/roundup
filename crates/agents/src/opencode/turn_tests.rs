use contracts::Weight;
use serde_json::{Value, json};

use super::*;

type OpenCode = Box<dyn AgentAdapter + Send>;

const CLOSING: &str = "I renamed it.\n\nWhich name should the old file get?";
const ASKS: (Kind, &str) = (Kind::NeedsYou, "asks: Which name should the old file get?");
const IDLE: (Kind, &str) = (Kind::Idle, "idle");
const WORKING: (Kind, &str) = (Kind::Working, "working");

fn hook(opencode: &mut OpenCode, payload: Value) -> Folded {
    assert!(crate::opencode::owns(&payload));
    opencode.observe(Observation::Signal(crate::opencode::cut(&payload)))
}

fn busy() -> Value {
    json!({"type": "session.status", "sessionID": "ses_a", "status": "busy"})
}

fn idle(text: &str) -> Value {
    json!({"type": "session.status", "sessionID": "ses_a", "status": "idle", "text": text})
}

fn permission(event: &str, id: &str) -> Value {
    json!({"type": format!("permission.{event}"), "id": id})
}

fn report(opencode: &mut OpenCode, kind: Kind) -> Folded {
    opencode.observe(Observation::Program {
        status: status(kind),
        blocked: None,
    })
}

fn shown(folded: &Folded) -> (Kind, &str) {
    let status = folded.view.status.as_ref().unwrap();
    (status.kind, &status.label)
}

fn working() -> OpenCode {
    let (mut opencode, _) = starting(|| 1);
    hook(&mut opencode, busy());
    opencode
}

#[test]
fn oa14_one_x_events_give_the_status() {
    let (mut opencode, _) = starting(|| 1);
    let ready = json!({"type": "session.status", "status": "idle"});
    assert_eq!(shown(&hook(&mut opencode, ready)), IDLE);
    let started = hook(&mut opencode, busy());
    assert_eq!(shown(&started), WORKING);
    let ended = hook(&mut opencode, idle("Done."));
    assert_eq!(shown(&ended), IDLE);
    assert_eq!(ended.view.finished, started.view.finished + 1);
    hook(&mut opencode, busy());
    let asked = json!({"type": "question.asked", "id": "que_1", "text": "Which name?"});
    let asked = hook(&mut opencode, asked);
    assert_eq!(shown(&asked), (Kind::NeedsYou, "Which name?"));
    let record = asked.changed.unwrap().waiting.unwrap();
    assert_eq!((record.weight, record.stop), (Weight::Deep, false));
    let answered = json!({"type": "question.replied", "id": "que_1"});
    assert_eq!(shown(&hook(&mut opencode, answered)), WORKING);
}

#[test]
fn oa14_two_open_permissions_need_two_answers() {
    let needs = (Kind::NeedsYou, "needs permission");
    let mut opencode = working();
    let asked = hook(&mut opencode, permission("asked", "per_1"));
    assert_eq!(shown(&asked), needs);
    assert_eq!(asked.changed.unwrap().waiting.unwrap().keys, None);
    hook(&mut opencode, permission("asked", "per_2"));
    let first = hook(&mut opencode, permission("replied", "per_1"));
    assert_eq!(shown(&first), needs);
    let second = hook(&mut opencode, permission("replied", "per_2"));
    assert_eq!(shown(&second), WORKING);
    hook(&mut opencode, permission("asked", "per_3"));
    assert_eq!(shown(&hook(&mut opencode, idle(""))), IDLE);
}

#[test]
fn oa14_a_reopen_holds_a_saved_dialog_until_its_answer() {
    let mut before = working();
    let saved = hook(&mut before, permission("asked", "per_1"));
    let (mut opencode, _) = starting(|| 1);
    opencode.observe(Observation::Restored(saved.view.status.unwrap()));
    let reported = opencode.observe(Observation::Tick);
    assert_eq!(shown(&reported), (Kind::NeedsYou, "needs permission"));
    let answered = hook(&mut opencode, permission("replied", "per_1"));
    assert_eq!(shown(&answered), WORKING);
}

#[test]
fn oa15_each_answer_that_asks_is_told_from_its_own_start() {
    let now = std::sync::Arc::new(std::sync::atomic::AtomicI64::new(1));
    let clock = std::sync::Arc::clone(&now);
    let (mut opencode, _) = starting(move || clock.load(std::sync::atomic::Ordering::SeqCst));
    let mut told = Vec::new();
    for at in [10, 20] {
        now.store(at, std::sync::atomic::Ordering::SeqCst);
        hook(&mut opencode, busy());
        now.store(at + 5, std::sync::atomic::Ordering::SeqCst);
        hook(&mut opencode, idle(CLOSING));
        let words = json!({"type": "session.idle", "sessionID": "ses_a", "text": CLOSING});
        let heard = hook(&mut opencode, words);
        assert_eq!(shown(&heard), ASKS);
        assert!(heard.completion_changed);
        let completed = heard.view.completed.unwrap();
        told.push((completed.1, completed.2));
    }
    assert_eq!(told[1], (20, 25));
}

#[test]
fn oa15_a_closing_question_is_needs_you_until_the_next_turn() {
    let mut one = working();
    let asked = hook(&mut one, idle(CLOSING));
    assert_eq!(shown(&asked), ASKS);
    assert!(asked.changed.unwrap().waiting.unwrap().stop);
    assert_eq!(shown(&hook(&mut one, busy())), WORKING);

    let (mut two, _) = starting(|| 1);
    report(&mut two, Kind::Working);
    let ended = json!({"type": "session.execution.succeeded", "text": CLOSING});
    assert_eq!(shown(&hook(&mut two, ended)).0, Kind::Working);
    assert_eq!(shown(&report(&mut two, Kind::Idle)), ASKS);
    let again = json!({"type": "session.execution.started"});
    assert_eq!(shown(&hook(&mut two, again)).0, Kind::Idle);
}

#[test]
fn oa15_a_closing_report_or_an_unsure_message_stays_idle() {
    for message in ["I renamed it and the tests pass.", "Hm.", ""] {
        let mut opencode = working();
        assert_eq!(
            shown(&hook(&mut opencode, idle(message))),
            IDLE,
            "{message}"
        );
    }
}

#[test]
fn oa16_a_failed_turn_reads_error_until_the_next_turn() {
    let failed = (Kind::Error, "bad request");
    let mut one = working();
    let error = json!({"type": "session.error", "sessionID": "ses_a", "text": "bad request\nmore"});
    hook(&mut one, error);
    assert_eq!(shown(&hook(&mut one, idle(""))), failed);
    assert_eq!(shown(&hook(&mut one, busy())), WORKING);

    let (mut two, _) = starting(|| 1);
    report(&mut two, Kind::Working);
    hook(
        &mut two,
        json!({"type": "session.execution.failed", "text": "bad request"}),
    );
    assert_eq!(shown(&report(&mut two, Kind::Idle)), failed);
    let prompt =
        json!({"type": "chat.message", "output": {"parts": [{"type": "text", "text": "go"}]}});
    assert_eq!(shown(&hook(&mut two, prompt)).0, Kind::Idle);
}

fn signalled(events: &str) -> Option<Vec<Value>> {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        println!("skipped: node is not on PATH");
        return None;
    }
    let fx = fixture();
    let signals = fx.data.join("signals.txt");
    let fake = format!("#!/bin/sh\ncat >> {0}\necho >> {0}\n", signals.display());
    std::fs::write(&fx.rup, fake).unwrap();
    launch_with(fx.var(), &fx.request()).unwrap();
    let plugin = fx.data.join("agents/7.opencode/index.js");
    let driver = format!(
        r#"const plugin = (await import({plugin:?})).default;
const one = async (events) => {{
  const hooks = await plugin.server({{}});
  await hooks.config({{}});
  for (const [type, properties] of events) {{
    if (type === "chat.message") await hooks[type](properties, {{ parts: [{{ type: "text", text: "go" }}] }});
    else if (type === "text") await hooks["experimental.text.complete"]({{ sessionID: properties.id }}, {{ text: properties.text }});
    else await hooks.event({{ event: {{ type, properties }} }});
  }}
}};
const two = async (events, sessions = {{}}) => {{
  const hooks = {{}};
  const stream = async function* () {{
    for (const [type, data] of events) yield {{ type, data }};
  }};
  plugin.setup({{
    session: {{ hook: (name, fn) => {{ hooks[name] = fn; }}, get: async ({{ sessionID }}) => sessions[sessionID] }},
    event: {{ subscribe: stream }},
  }});
  for (const sessionID of Object.keys(sessions)) await hooks.prompt({{ sessionID, prompt: {{ text: sessionID }} }});
  await new Promise((done) => setTimeout(done, 50));
}};
{events}
process.exit(0);
"#
    );
    let out = std::process::Command::new("node")
        .args(["--input-type=module", "-e", &driver])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let lines = std::fs::read_to_string(&signals).unwrap();
    let lines = lines.lines().filter(|line| !line.is_empty());
    Some(
        lines
            .map(|line| serde_json::from_str(line).unwrap())
            .collect(),
    )
}

#[test]
fn oa14_the_plugin_signals_each_one_x_change_once() {
    let Some(sent) = signalled(
        r#"await one([
  ["session.status", { sessionID: "ses_a", status: { type: "busy" } }],
  ["session.status", { sessionID: "ses_a", status: { type: "retry" } }],
  ["permission.asked", { sessionID: "ses_a", id: "per_1" }],
  ["permission.replied", { sessionID: "ses_a", requestID: "per_1", reply: "once" }],
  ["question.asked", { sessionID: "ses_a", id: "que_1", questions: [{ question: "Which?" }] }],
  ["question.rejected", { sessionID: "ses_a", requestID: "que_1" }],
  ["session.status", { sessionID: "ses_a", status: { type: "idle" } }],
  ["session.idle", { sessionID: "ses_a" }],
]);"#,
    ) else {
        return;
    };
    assert_eq!(
        sent,
        [
            json!({"type": "session.status", "status": "idle"}),
            busy(),
            permission("asked", "per_1"),
            permission("replied", "per_1"),
            json!({"type": "question.asked", "id": "que_1", "text": "Which?"}),
            json!({"type": "question.rejected", "id": "que_1"}),
            idle(""),
        ]
    );
}

fn texts(sent: &[Value], event: &str) -> Vec<String> {
    let ends = sent.iter().filter(|payload| payload["type"] == event);
    ends.filter_map(|payload| Some(payload["text"].as_str()?.to_owned()))
        .collect()
}

#[test]
fn oa15_the_plugin_signals_only_the_last_steps_text() {
    let Some(sent) = signalled(
        r#"const id = "ses_a";
const status = (type) => ["session.status", { sessionID: id, status: { type } }];
const finish = (reason) => ["message.part.updated", { sessionID: id, part: { type: "step-finish", reason } }];
await one([
  status("busy"), ["text", { id, text: "Shall I look?" }], finish("tool-calls"), status("idle"),
  status("busy"), ["text", { id, text: "Look." }], finish("tool-calls"),
  ["text", { id, text: "Which one?" }], finish("stop"), status("idle"),
  status("busy"), ["text", { id, text: "Cut sho" }], status("idle"),
]);
const run = (type, data) => [`session.${type}`, { sessionID: id, ...data }];
await two([
  run("execution.started"), run("text.ended", { text: "Shall I look?" }), run("step.ended", { finish: "tool-calls" }), run("execution.succeeded"),
  run("execution.started"), run("text.ended", { text: "Which two?" }), run("step.ended", { finish: "stop" }), run("execution.succeeded"),
]);"#,
    ) else {
        return;
    };
    assert_eq!(texts(&sent, "session.status"), ["", "Which one?", ""]);
    assert_eq!(
        texts(&sent, "session.execution.succeeded"),
        ["", "Which two?"]
    );
}

#[test]
fn oa16_the_plugin_signals_a_failure_but_no_stop() {
    let Some(sent) = signalled(
        r#"const error = (name, message) => ["session.error", { sessionID: "ses_a", error: { name, data: { message } } }];
await one([error("MessageAbortedError", "Aborted"), error("APIError", "bad request")]);
await two([
  ["session.execution.interrupted", { sessionID: "ses_a", reason: "user" }],
  ["session.execution.failed", { sessionID: "ses_a", error: { message: "no model" } }],
]);"#,
    ) else {
        return;
    };
    assert_eq!(
        sent[1..],
        [
            json!({"type": "session.error", "sessionID": "ses_a", "text": "bad request"}),
            json!({"type": "session.execution.failed", "sessionID": "ses_a", "text": "no model"}),
        ]
    );
}

#[test]
fn oa17_a_subagent_neither_ends_the_turn_nor_names_the_agent() {
    let Some(sent) = signalled(
        r#"await one([
  ["session.created", { sessionID: "ses_sub", info: { id: "ses_sub", parentID: "ses_a" } }],
  ["chat.message", { sessionID: "ses_sub" }],
  ["session.status", { sessionID: "ses_sub", status: { type: "busy" } }],
  ["permission.asked", { sessionID: "ses_sub", id: "per_1" }],
  ["session.error", { sessionID: "ses_sub", error: { name: "APIError" } }],
  ["session.idle", { sessionID: "ses_sub" }],
]);
await two(
  [
    ["session.created", { sessionID: "ses_two", parentID: "ses_b" }],
    ["session.execution.started", { sessionID: "ses_two" }],
    ["session.execution.succeeded", { sessionID: "ses_two" }],
  ],
  { ses_three: { parentID: "ses_b" }, ses_b: {} },
);"#,
    ) else {
        return;
    };
    let named: Vec<_> = sent
        .iter()
        .filter_map(|payload| crate::opencode::see(payload)?.conversation)
        .collect();
    assert_eq!(named, ["ses_b"]);
    assert_eq!(sent[1], permission("asked", "per_1"));
    assert_eq!(sent.len(), 3);
}

fn shell(event: &str) -> Value {
    json!({"type": format!("shell.{event}"), "id": "sh_1", "command": "sleep 8"})
}

#[test]
fn oa18_a_background_command_keeps_the_agent_working() {
    let (mut opencode, _) = starting(|| 1);
    report(&mut opencode, Kind::Working);
    hook(&mut opencode, shell("running"));
    let waiting = report(&mut opencode, Kind::Idle);
    assert_eq!(shown(&waiting), (Kind::Working, "waiting on `sleep 8`"));
    assert_eq!(waiting.view.waits[0].command.as_deref(), Some("sleep 8"));
    let ended = hook(&mut opencode, shell("ended"));
    assert_eq!(shown(&ended).0, Kind::Idle);
    assert_eq!(ended.view.waits, []);
}

#[test]
fn oa18_a_reopen_keeps_an_open_command() {
    let (mut opencode, _) = starting(|| 1);
    report(&mut opencode, Kind::Working);
    hook(&mut opencode, shell("running"));
    let reported = report(&mut opencode, Kind::Idle).view;
    let saved = serde_json::to_string(&reported.retained).unwrap();
    let (mut opencode, _) = starting(|| 1);
    opencode.observe(Observation::Resumed(serde_json::from_str(&saved).unwrap()));
    opencode.observe(Observation::Restored(reported.status.unwrap()));
    let waiting = report(&mut opencode, Kind::Idle);
    assert_eq!(shown(&waiting), (Kind::Working, "waiting on `sleep 8`"));
    assert_eq!(waiting.view.waits, reported.waits);
    let ended = hook(&mut opencode, shell("ended"));
    assert_eq!(shown(&ended).0, Kind::Idle);
}

#[test]
fn oa18_the_plugin_signals_only_background_commands() {
    let Some(sent) = signalled(
        r#"const job = (kind, id, status) => ["experimental.job.updated", { info: { kind, id, status, command: "sleep 8" } }];
await two([job("shell", "sh_1", "running"), job("subagent", "ses_x", "running"), job("shell", "sh_1", "completed")]);"#,
    ) else {
        return;
    };
    let mut ended = shell("ended");
    ended.as_object_mut().unwrap().remove("command");
    assert_eq!(sent, [shell("running"), ended]);
}
