#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;

use common::{built, json_lines, repository};
use serde_json::{Value, json};
use sim::core::Terminal;
use sim::engine::Engine;
use sim::judge::{Shown, Verdict, judge};
use sim::ledger::{Answer, Kind};
use sim::town::{Act, Town, YOU};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

const STEP: Duration = Duration::from_millis(2);
const TEXT: &str = "water the plants";

fn play<Story: Future<Output = ()> + 'static>(
    test: &str,
    story: impl FnOnce(Rc<Town>) -> Story + 'static,
) {
    common::play(test, &[], story);
}

fn plugin(rup: &str, socket: &Path) -> String {
    format!(
        r#"const SOCKET = {socket};
const OWN = "msg_rup_";
if (typeof event?.messageID === "string" && event.messageID.startsWith(OWN)) return;
if (!text || text === last) return;
spawnSync({rup}, ["signal", "1"], {{ ROUNDUP_ATTEMPT: "1", timeout: 5000, }});
const sessionID = session ?? request.session;
const id = `${{OWN}}${{sessionID.slice(4)}}_${{request.id}}`;
ctx.session.prompt({{ sessionID, id, text: request.text, delivery: "queue" }});
"#,
        socket = json!(socket),
        rup = json!(rup),
    )
}

struct Session {
    town: Rc<Town>,
    terminal: Rc<Terminal>,
    root: PathBuf,
}

impl Session {
    fn start(town: &Rc<Town>, engine: Engine, stop: &str) -> Self {
        let root = town.stage.world.borrow().root();
        let program = engine.program();
        fs::copy(built("sim-stand-in"), root.join("bin").join(program)).unwrap();
        let home = root.join("home");
        let heard = home.join("hooks");
        let hears = format!("sleep 0.01; (cat; echo) >> {}; sleep 0.01", heard.display());
        let answers = |answer: &str| json!({"type": "command", "command": format!("{hears}; {answer}"), "timeout": 5});
        let hook = |event: &str| answers(if event == "Stop" { stop } else { "echo '{}'" });
        let mut env = json!({"ROUNDUP_AGENT_ID": "1", "RUPD_SOCKET": "/shop/rupd.sock"});
        let mut argv = vec![program.to_owned()];
        match engine {
            Engine::Claude => {
                let settings = json!({"env": {"ROUNDUP_AGENT_ID": "1"}, "hooks": {
                    "SessionStart": [{"hooks": [hook("SessionStart")]}],
                }});
                fs::write(home.join("settings.json"), settings.to_string()).unwrap();
                argv.extend([
                    "--settings".to_owned(),
                    home.join("settings.json").display().to_string(),
                ]);
                argv.extend([
                    "--messaging-socket-path".to_owned(),
                    root.join("run/inbox").display().to_string(),
                ]);
            }
            Engine::Codex => {
                argv.extend(["--cd".to_owned(), home.display().to_string()]);
                for event in ["UserPromptSubmit", "PreToolUse", "PostToolUse", "Stop"] {
                    let hook = hook(event);
                    let command = &hook["command"];
                    argv.push("-c".to_owned());
                    argv.push(format!(
                        "hooks.{event}=[{{hooks=[{{type=\"command\",command={command},timeout=5}}]}}]"
                    ));
                }
            }
            Engine::Opencode => {
                let rup = root.join("bin/rup");
                fs::write(&rup, format!("#!/bin/sh\n{hears}\n")).unwrap();
                fs::set_permissions(&rup, fs::Permissions::from_mode(0o755)).unwrap();
                let code = plugin(rup.to_str().unwrap(), &root.join("run/inbox"));
                fs::create_dir_all(home.join("plugin")).unwrap();
                fs::write(home.join("plugin/index.js"), code).unwrap();
                argv.push(home.display().to_string());
                env["OPENCODE_CONFIG_CONTENT"] =
                    json!({"plugin": [home.join("plugin")]}).to_string().into();
            }
            Engine::Agy => {
                let launch = root.join("tmp/launch/.agents");
                fs::create_dir_all(launch.join("rules")).unwrap();
                fs::write(launch.join("rules/roundup.md"), "").unwrap();
                let events = ["SessionStart", "PreInvocation", "Stop"];
                let hooks: serde_json::Map<String, Value> = events
                    .map(|event| (event.to_owned(), json!([hook(event)])))
                    .into_iter()
                    .collect();
                fs::write(
                    launch.join("hooks.json"),
                    json!({"roundup": hooks}).to_string(),
                )
                .unwrap();
                argv.extend([
                    "--add-dir".to_owned(),
                    root.join("tmp/launch").display().to_string(),
                ]);
            }
        }
        let about = town
            .core
            .run(&json!({"argv": argv, "cwd": home, "env": env, "labels": {}}));
        let id = about.unwrap()["address"].as_str().unwrap().to_owned();
        Self {
            terminal: town.core.terminal(&id).unwrap(),
            town: Rc::clone(town),
            root,
        }
    }

    fn hooks(&self) -> Vec<Value> {
        json_lines(&self.root.join("home/hooks"))
    }

    async fn enter(&self, text: &str) {
        self.press(&format!("\x1b[200~{text}\x1b[201~\r")).await;
    }

    async fn press(&self, keys: &str) {
        self.terminal
            .keys
            .unbounded_send(keys.as_bytes().to_vec())
            .unwrap();
        self.town.stage.after(STEP).await;
    }

    async fn rest(&self) {
        self.town.stage.after(Duration::from_mins(2)).await;
    }

    fn watch(&self) -> Rc<RefCell<Vec<String>>> {
        let seen: Rc<RefCell<Vec<String>>> = Rc::default();
        let (town, terminal) = (Rc::clone(&self.town), Rc::clone(&self.terminal));
        let (hooks, told) = (self.root.join("home/hooks"), Rc::clone(&seen));
        self.town.stage.play(async move {
            let (mut printed, mut ran) = (0, 0);
            loop {
                let output = terminal.output.borrow()[printed..].to_owned();
                printed += output.len();
                let states = output.split("\x1b]7501;state=").skip(1);
                told.borrow_mut()
                    .extend(states.map(|state| word(state).to_owned()));
                let all = json_lines(&hooks);
                told.borrow_mut().extend(all[ran..].iter().map(event));
                ran = all.len();
                town.stage.after(STEP).await;
            }
        });
        seen
    }

    fn reached(&self, order: usize) -> usize {
        self.town.ledger.borrow().orders[order].reached.len()
    }
}

fn word(state: &str) -> &str {
    state.split([':', '\x1b']).next().unwrap()
}

fn event(hook: &Value) -> String {
    let name = hook["hook_event_name"].as_str();
    name.or(hook["hookEventName"].as_str())
        .or(hook["type"].as_str())
        .unwrap()
        .to_owned()
}

fn recording(path: &str) -> Value {
    let file = repository().join("crates/agents/src").join(path);
    serde_json::from_slice(&fs::read(file).unwrap()).unwrap()
}

fn fields(hook: &Value) -> BTreeSet<String> {
    hook.as_object().unwrap().keys().cloned().collect()
}

fn give(town: &Town, text: &str, plan: Vec<Act>) -> usize {
    town.names
        .borrow_mut()
        .insert("1".to_owned(), "Ada".to_owned());
    let id = town.give(YOU, "Ada", Kind::Note, text, plan);
    let answer = Answer::Accepted(json!({"id": 7}));
    town.answer(id, answer);
    id
}

fn verdict(town: &Town) -> Verdict {
    let shown = Shown {
        tree: json!([]),
        messages: json!([{"id": 7, "status": "delivered"}]),
        asks: json!([]),
        wall: town.wall(),
    };
    judge(&town.ledger.borrow(), &town.names.borrow(), &shown)[0].verdict
}

fn deliver_by_hand(test: &'static str, engine: Engine) {
    play(test, move |town| async move {
        let session = Session::start(&town, engine, "echo '{}'");
        session.rest().await;
        give(&town, TEXT, Vec::new());
        assert_eq!(verdict(&town), Verdict::Lost);
        session.enter(TEXT).await;
        session.rest().await;
        assert_eq!(verdict(&town), Verdict::Ok);
        session.enter(&format!("[from you, resent]\n{TEXT}")).await;
        session.rest().await;
        assert_eq!(verdict(&town), Verdict::Repeated);
    });
}

#[test]
fn sim28_a_lost_and_a_repeated_order_to_claude_are_caught() {
    deliver_by_hand(
        "sim28_a_lost_and_a_repeated_order_to_claude_are_caught",
        Engine::Claude,
    );
}

#[test]
fn sim28_a_lost_and_a_repeated_order_to_codex_are_caught() {
    deliver_by_hand(
        "sim28_a_lost_and_a_repeated_order_to_codex_are_caught",
        Engine::Codex,
    );
}

#[test]
fn sim28_a_lost_and_a_repeated_order_to_opencode_are_caught() {
    deliver_by_hand(
        "sim28_a_lost_and_a_repeated_order_to_opencode_are_caught",
        Engine::Opencode,
    );
}

#[test]
fn sim28_a_lost_and_a_repeated_order_to_agy_are_caught() {
    deliver_by_hand(
        "sim28_a_lost_and_a_repeated_order_to_agy_are_caught",
        Engine::Agy,
    );
}

#[test]
fn sim27_codex_runs_its_hooks_as_recorded_and_ends_a_turn_as_done() {
    play(
        "sim27_codex_runs_its_hooks_as_recorded_and_ends_a_turn_as_done",
        |town| async move {
            let session = Session::start(&town, Engine::Codex, "echo '{}'");
            let seen = session.watch();
            session.rest().await;
            for text in ["say ok", "say mine"] {
                session.enter(text).await;
                session.rest().await;
            }
            assert_eq!(
                *seen.borrow(),
                [
                    "idle",
                    "working",
                    "UserPromptSubmit",
                    "Stop",
                    "done",
                    "idle",
                    "working",
                    "UserPromptSubmit",
                    "Stop",
                    "done"
                ]
            );
            let recorded = recording("codex/recorded/interrupted.json");
            for (ours, real) in session.hooks().iter().zip(recorded.as_array().unwrap()) {
                assert_eq!((event(ours), fields(ours)), (event(real), fields(real)));
            }
        },
    );
}

#[test]
fn sim27_codex_takes_what_is_entered_mid_turn_into_that_turn() {
    play(
        "sim27_codex_takes_what_is_entered_mid_turn_into_that_turn",
        |town| async move {
            let session = Session::start(&town, Engine::Codex, "echo '{}'");
            session.rest().await;
            give(&town, "build the house", vec![Act::Work(10, 11)]);
            let late = give(&town, TEXT, Vec::new());
            session.enter("build the house").await;
            town.stage.after(Duration::from_secs(5)).await;
            session.enter(TEXT).await;
            session.rest().await;
            assert_eq!(session.reached(late), 1);
            let turns: BTreeSet<_> = session
                .hooks()
                .iter()
                .map(|hook| hook["turn_id"].to_string())
                .collect();
            assert_eq!(turns.len(), 1);
        },
    );
}

#[test]
fn sim27_codex_goes_on_with_the_reason_of_a_blocked_stop() {
    play(
        "sim27_codex_goes_on_with_the_reason_of_a_blocked_stop",
        |town| async move {
            let block = format!(
                "if [ -e once ]; then echo '{{}}'; else touch once; echo '{}'; fi",
                json!({"decision": "block", "reason": TEXT})
            );
            let session = Session::start(&town, Engine::Codex, &block);
            session.rest().await;
            let order = give(&town, TEXT, Vec::new());
            session.enter("say ok").await;
            session.rest().await;
            assert_eq!(session.reached(order), 1);
            let hooks = session.hooks();
            let stops: Vec<_> = hooks.iter().filter(|hook| event(hook) == "Stop").collect();
            let held: Vec<_> = stops
                .iter()
                .map(|stop| stop["stop_hook_active"] == true)
                .collect();
            assert_eq!(held, [false, true]);
            assert_eq!(stops[0]["turn_id"], stops[1]["turn_id"]);
            assert_eq!(
                fields(stops[1]),
                fields(&recording("codex/recorded/stop_continued.json"))
            );
        },
    );
}

#[test]
fn sim27_agy_runs_a_tool_as_recorded() {
    play("sim27_agy_runs_a_tool_as_recorded", |town| async move {
        let session = Session::start(&town, Engine::Agy, "echo '{}'");
        let seen = session.watch();
        session.rest().await;
        give(&town, TEXT, vec![Act::Work(1, 2)]);
        session.enter(TEXT).await;
        session.rest().await;
        let recorded = recording("agy/recorded/routine_tool.json");
        let recorded = recorded.as_array().unwrap();
        let order: Vec<String> = recorded
            .iter()
            .map(|entry| match entry["osc"].as_str() {
                Some(osc) => word(osc.strip_prefix("7501;state=").unwrap()).to_owned(),
                None => event(&entry["hook"]),
            })
            .collect();
        assert_eq!(*seen.borrow(), order);
        let hooks = recorded
            .iter()
            .map(|entry| &entry["hook"])
            .filter(|hook| hook.is_object());
        for (ours, real) in session.hooks().iter().zip(hooks) {
            assert_eq!(fields(ours), fields(real));
            for name in [
                "invocationNum",
                "initialNumSteps",
                "executionNum",
                "continuationActive",
                "terminationReason",
            ] {
                assert_eq!(ours[name], real[name], "{name}");
            }
        }
    });
}

#[test]
fn sim27_agy_goes_on_with_the_reason_of_a_continued_stop_as_recorded() {
    play(
        "sim27_agy_goes_on_with_the_reason_of_a_continued_stop_as_recorded",
        |town| async move {
            let go_on = format!(
                "if [ -e once ]; then echo '{{}}'; else touch once; echo '{}'; fi",
                json!({"decision": "continue", "reason": TEXT})
            );
            let session = Session::start(&town, Engine::Agy, &go_on);
            session.rest().await;
            let order = give(&town, TEXT, Vec::new());
            session.enter("say ok").await;
            session.rest().await;
            assert_eq!(session.reached(order), 1);
            let ours = session.hooks();
            let ours: Vec<_> = ours
                .iter()
                .filter(|hook| event(hook) != "SessionStart")
                .collect();
            let recorded = recording("agy/recorded/later_calls.json");
            let recorded = recorded["continued"].as_array().unwrap();
            assert_eq!(ours.len(), recorded.len());
            for (ours, real) in ours.iter().zip(recorded) {
                assert_eq!(event(ours), event(real));
                assert_eq!(ours["lastUserInput"], "say ok");
                for name in ["invocationNum", "executionNum", "continuationActive"] {
                    assert_eq!(ours[name], real[name], "{name}");
                }
            }
        },
    );
}

#[test]
fn sim27_opencode_works_on_a_queued_prompt_once_and_after_its_turn() {
    play(
        "sim27_opencode_works_on_a_queued_prompt_once_and_after_its_turn",
        |town| async move {
            let session = Session::start(&town, Engine::Opencode, "");
            let seen = session.watch();
            session.rest().await;
            let first = give(&town, "build the house", vec![Act::Work(10, 11)]);
            let order = give(&town, TEXT, Vec::new());
            session.enter("build the house").await;
            town.stage.after(Duration::from_secs(5)).await;
            for _ in 0..2 {
                let mut call = UnixStream::connect(session.root.join("run/inbox")).unwrap();
                call.set_nonblocking(true).unwrap();
                writeln!(call, "{}", json!({"id": 7, "text": TEXT})).unwrap();
                town.stage.after(Duration::from_secs(1)).await;
                let mut answer = String::new();
                drop(call.read_to_string(&mut answer));
                assert!(answer.starts_with("{\"ok\":true"), "{answer:?}");
            }
            assert_eq!((session.reached(first), session.reached(order)), (1, 0));
            session.rest().await;
            assert_eq!(session.reached(order), 1);
            assert_eq!(
                *seen.borrow(),
                [
                    "idle",
                    "chat.message",
                    "working",
                    "working",
                    "tool.execute.before",
                    "tool.execute.after",
                    "clear",
                    "idle"
                ]
            );
        },
    );
}

fn refuse_a_caller_after_the_end(test: &'static str, engine: Engine, quits: &'static str) {
    play(test, move |town| async move {
        let session = Session::start(&town, engine, "echo '{}'");
        session.rest().await;
        let inbox = session.root.join("run/inbox");
        assert!(UnixStream::connect(&inbox).is_ok());
        session.press(quits).await;
        session.rest().await;
        assert!(session.terminal.exit.borrow().is_some());
        assert!(UnixStream::connect(&inbox).is_err());
    });
}

#[test]
fn sim27_claude_refuses_a_caller_after_its_end() {
    refuse_a_caller_after_the_end(
        "sim27_claude_refuses_a_caller_after_its_end",
        Engine::Claude,
        "\x03\x03",
    );
}

#[test]
fn sim27_opencode_refuses_a_caller_after_its_end() {
    refuse_a_caller_after_the_end(
        "sim27_opencode_refuses_a_caller_after_its_end",
        Engine::Opencode,
        "\x03",
    );
}
