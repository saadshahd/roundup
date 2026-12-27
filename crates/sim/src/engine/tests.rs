//! The pretend programs one by one, and against the recordings in `crates/agents/src/*/recorded`. The rows of
//! `CALIBRATION.md` name these tests.

use super::{Engine, Team};
use crate::app::App;
use crate::core::Terminal;
use crate::judge::{Shown, Verdict, judge};
use crate::ledger::{Answer, Kind};
use crate::stage::Stage;
use crate::town::{self, Act, Habits, Town};
use crate::user::YOU;
use futures::executor::LocalPool;
use serde_json::{Value, json};
use sim::{Config, World, isolate};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fs;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

pub const STEP: Duration = Duration::from_millis(2);
const TEXT: &str = "water the plants";

pub fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub fn json_lines(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

/// Puts the stand-in into the world under a program's name.
pub fn install(root: &Path, program: &str) {
    let built = std::env::current_exe().unwrap();
    let stand_in = built
        .ancestors()
        .map(|above| above.join("sim-stand-in"))
        .find(|path| path.is_file())
        .expect("sim-stand-in above this test");
    fs::copy(stand_in, root.join("bin").join(program)).unwrap();
}

/// Runs a story in a world of its own, which has agent programs and no roundup.
pub fn play_story<Story: Future<Output = ()> + 'static>(
    test: &str,
    story: impl FnOnce(Rc<Town>) -> Story + 'static,
) {
    if !isolate::enter_test(test) {
        return;
    }
    let world = World::new(&Config::default());
    let mut pool = LocalPool::new();
    let stage = Stage::new(world, &pool, 1);
    let trace = Rc::default();
    let app = App::new(&stage, &trace, PathBuf::from("/shop"));
    let team = Rc::new(Team::new(&[Engine::Claude]));
    let town = Rc::new(Town::new(&stage, trace, app, Habits::default(), team));
    town::open(&[Rc::clone(&town)]);
    let ended = stage.run(&mut pool, Duration::from_hours(1), story(town));
    assert!(ended.is_ok(), "the story did not end");
}

fn play<Story: Future<Output = ()> + 'static>(
    test: &str,
    story: impl FnOnce(Rc<Town>) -> Story + 'static,
) {
    play_story(&format!("engine::tests::{test}"), story);
}

/// Of roundup's plugin, what the pretend OpenCode reads.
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

/// One pretend program in a Terminal, started as roundup starts it; its hooks write down what they hear.
struct Session {
    town: Rc<Town>,
    terminal: Rc<Terminal>,
    root: PathBuf,
}

impl Session {
    fn start(town: &Rc<Town>, engine: Engine, stop: &str) -> Self {
        let root = town.stage.world.borrow().root();
        let program = engine.program();
        install(&root, program);
        let home = root.join("home");
        let heard = home.join("hooks");
        // It takes a little time on both sides, so that what the screen shows before and after it is seen so.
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
                    // A string in JSON is the same string in TOML.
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
        self.town.stage.sleep(STEP).await;
    }

    /// Lets the program start, or finish all that it has to do.
    async fn rest(&self) {
        self.town.stage.sleep(Duration::from_mins(2)).await;
    }

    /// Writes down the hooks and the states as they come.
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
                town.stage.sleep(STEP).await;
            }
        });
        seen
    }

    /// The texts that the model got.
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

/// What the judge says when roundup shows the order as delivered.
fn verdict(town: &Town) -> Verdict {
    let shown = Shown {
        tree: json!([]),
        messages: json!([{"id": 7, "status": "delivered"}]),
        asks: json!([]),
        wall: town.wall(),
    };
    judge(&town.ledger.borrow(), &town.names.borrow(), &shown)[0].verdict
}

/// Types an order this many times to a program, while roundup shows it as delivered.
fn deliver_by_hand(test: &'static str, engine: Engine) {
    play(test, move |town| async move {
        let session = Session::start(&town, engine, "echo '{}'");
        session.rest().await;
        give(&town, TEXT, Vec::new());
        assert_eq!(verdict(&town), Verdict::Lost);
        session.enter(TEXT).await;
        session.rest().await;
        assert_eq!(verdict(&town), Verdict::Ok);
        // The note that roundup writes when it types an order again changes nothing about the order.
        session.enter(&format!("[from you, resent]\n{TEXT}")).await;
        session.rest().await;
        assert_eq!(verdict(&town), Verdict::Repeated);
    });
}

#[test]
fn a_lost_and_a_repeated_order_to_claude_are_caught() {
    deliver_by_hand(
        "a_lost_and_a_repeated_order_to_claude_are_caught",
        Engine::Claude,
    );
}

#[test]
fn a_lost_and_a_repeated_order_to_codex_are_caught() {
    deliver_by_hand(
        "a_lost_and_a_repeated_order_to_codex_are_caught",
        Engine::Codex,
    );
}

#[test]
fn a_lost_and_a_repeated_order_to_opencode_are_caught() {
    deliver_by_hand(
        "a_lost_and_a_repeated_order_to_opencode_are_caught",
        Engine::Opencode,
    );
}

#[test]
fn a_lost_and_a_repeated_order_to_agy_are_caught() {
    deliver_by_hand("a_lost_and_a_repeated_order_to_agy_are_caught", Engine::Agy);
}

#[test]
fn codex_runs_its_hooks_as_recorded_and_ends_a_turn_as_done() {
    play(
        "codex_runs_its_hooks_as_recorded_and_ends_a_turn_as_done",
        |town| async move {
            let session = Session::start(&town, Engine::Codex, "echo '{}'");
            let seen = session.watch();
            session.rest().await;
            for text in ["say ok", "say mine"] {
                session.enter(text).await;
                session.rest().await;
            }
            // The first key after a turn takes the "done" back.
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
fn codex_takes_what_is_entered_mid_turn_into_that_turn() {
    play(
        "codex_takes_what_is_entered_mid_turn_into_that_turn",
        |town| async move {
            let session = Session::start(&town, Engine::Codex, "echo '{}'");
            session.rest().await;
            give(&town, "build the house", vec![Act::Work(10, 11)]);
            let late = give(&town, TEXT, Vec::new());
            session.enter("build the house").await;
            town.stage.sleep(Duration::from_secs(5)).await;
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
fn codex_goes_on_with_the_reason_of_a_blocked_stop() {
    play(
        "codex_goes_on_with_the_reason_of_a_blocked_stop",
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
fn agy_runs_a_tool_as_recorded() {
    play("agy_runs_a_tool_as_recorded", |town| async move {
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
fn agy_goes_on_with_the_reason_of_a_continued_stop_as_recorded() {
    play(
        "agy_goes_on_with_the_reason_of_a_continued_stop_as_recorded",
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
fn opencode_works_on_a_queued_prompt_once_and_after_its_turn() {
    play(
        "opencode_works_on_a_queued_prompt_once_and_after_its_turn",
        |town| async move {
            let session = Session::start(&town, Engine::Opencode, "");
            let seen = session.watch();
            session.rest().await;
            let first = give(&town, "build the house", vec![Act::Work(10, 11)]);
            let order = give(&town, TEXT, Vec::new());
            session.enter("build the house").await;
            town.stage.sleep(Duration::from_secs(5)).await;
            for _ in 0..2 {
                let mut call = UnixStream::connect(session.root.join("run/inbox")).unwrap();
                call.set_nonblocking(true).unwrap();
                writeln!(call, "{}", json!({"id": 7, "text": TEXT})).unwrap();
                town.stage.sleep(Duration::from_secs(1)).await;
                let mut answer = String::new();
                drop(call.read_to_string(&mut answer));
                assert!(answer.starts_with("{\"ok\":true"), "{answer:?}");
            }
            assert_eq!((session.reached(first), session.reached(order)), (1, 0));
            session.rest().await;
            assert_eq!(session.reached(order), 1);
            // Only the user's own prompt rings roundup's hook, and OpenCode works without a pause between the two.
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

/// Nobody hears a caller on the socket of a program that has ended.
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
fn claude_refuses_a_caller_after_its_end() {
    refuse_a_caller_after_the_end(
        "claude_refuses_a_caller_after_its_end",
        Engine::Claude,
        "\x03\x03",
    );
}

#[test]
fn opencode_refuses_a_caller_after_its_end() {
    refuse_a_caller_after_the_end(
        "opencode_refuses_a_caller_after_its_end",
        Engine::Opencode,
        "\x03",
    );
}
