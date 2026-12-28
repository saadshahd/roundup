#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;

use common::built;
use futures::StreamExt as _;
use futures::executor::LocalPool;
use serde_json::{Value, json};
use sim::core::Terminal;
use sim::ledger::Kind;
use sim::link::joins;
use sim::stage::Stage;
use sim::town::{Act, Town, YOU};
use sim::{Config, World, claude, isolate};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

const STEP: Duration = Duration::from_millis(2);
const HOOKS: [&str; 7] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "Stop",
    "SessionEnd",
    "Interrupt",
];

struct Session {
    town: Rc<Town>,
    terminal: Rc<Terminal>,
    root: PathBuf,
}

impl Session {
    fn start(town: &Rc<Town>, more: &[&str]) -> Self {
        let root = town.stage.world.borrow().root();
        let command = format!(
            "sleep 0.01; (cat; echo) >> {}; sleep 0.01",
            root.join("home/hooks").display()
        );
        let hook = json!([{"hooks": [{"type": "command", "command": command, "timeout": 5}]}]);
        let hooks: BTreeMap<&str, &Value> = HOOKS.iter().map(|event| (*event, &hook)).collect();
        let settings = root.join("home/settings.json");
        fs::write(
            &settings,
            json!({"hooks": hooks, "env": {"ROUNDUP_AGENT_ID": "1"}}).to_string(),
        )
        .unwrap();
        let (settings, inbox) = (settings.to_str().unwrap(), root.join("run/inbox"));
        let own = [
            "claude",
            "--settings",
            settings,
            "--messaging-socket-path",
            inbox.to_str().unwrap(),
        ];
        let argv = [&own[..], more].concat();
        let about = town
            .core
            .run(&json!({"argv": argv, "cwd": root.join("home"), "env": {"RUPD_SOCKET": "/shop/rupd.sock"}, "labels": {}}));
        let id = about.unwrap()["address"].as_str().unwrap().to_owned();
        Self {
            terminal: town.core.terminal(&id).unwrap(),
            town: Rc::clone(town),
            root,
        }
    }

    fn press(&self, keys: &[u8]) {
        drop(self.terminal.keys.unbounded_send(keys.to_vec()));
    }

    fn hooks(&self) -> Vec<Value> {
        json_lines(&self.root.join("home/hooks"))
    }

    fn heard(&self, event: &str) -> usize {
        self.hooks()
            .iter()
            .filter(|hook| hook["hook_event_name"] == event)
            .count()
    }

    async fn until(&self, what: &str, holds: impl Fn(&Self) -> bool) {
        let limit = self.town.stage.now() + Duration::from_mins(2);
        while !holds(self) {
            assert!(self.town.stage.now() < limit, "no {what} in 2 minutes");
            self.town.stage.after(STEP).await;
        }
    }

    async fn ready(&self) {
        self.until("start", |session| session.heard("SessionStart") == 1)
            .await;
    }

    fn transcript(&self) -> Vec<Value> {
        let folders = fs::read_dir(self.root.join("home/.claude/projects")).unwrap();
        folders
            .flat_map(|folder| fs::read_dir(folder.unwrap().path()).unwrap())
            .flat_map(|file| json_lines(&file.unwrap().path()))
            .collect()
    }

    fn write_notes(&self, notes: &[Value]) {
        let sessions = fs::read_dir(self.root.join("home/.claude/sessions")).unwrap();
        let key = sessions
            .map(|file| file.unwrap().path())
            .find(|path| path.extension().is_some_and(|end| end == "key"))
            .unwrap();
        let token = json_lines(&key)[0]["peerToken"].clone();
        let mut inbox = UnixStream::connect(self.root.join("run/inbox")).unwrap();
        writeln!(inbox, "{}", json!({"type": "auth", "token": token})).unwrap();
        for note in notes {
            writeln!(inbox, "{note}").unwrap();
        }
    }

    fn watch(&self) -> Rc<RefCell<Vec<String>>> {
        let seen: Rc<RefCell<Vec<String>>> = Rc::default();
        let (town, terminal, hooks) = (
            Rc::clone(&self.town),
            Rc::clone(&self.terminal),
            self.root.join("home/hooks"),
        );
        let told = Rc::clone(&seen);
        self.town.stage.play(async move {
            let (mut printed, mut ran) = (0, 0);
            loop {
                let output = terminal.output.borrow()[printed..].to_owned();
                printed += output.len();
                told.borrow_mut().extend(titles(&output));
                let all = json_lines(&hooks);
                told.borrow_mut()
                    .extend(all[ran..].iter().filter_map(known_hook));
                ran = all.len();
                town.stage.after(STEP).await;
            }
        });
        seen
    }
}

fn titles(output: &str) -> Vec<String> {
    let titles = output.split("\x1b]0;").skip(1);
    titles
        .filter_map(|title| match title.chars().next() {
            Some('\u{2733}') => Some("waits".to_owned()),
            Some('\u{25d0}' | '\u{25d1}') => Some("works".to_owned()),
            _ => None,
        })
        .collect()
}

fn known_hook(hook: &Value) -> Option<String> {
    let event = hook["hook_event_name"].as_str()?;
    HOOKS.contains(&event).then(|| event.to_owned())
}

fn repository() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn json_lines(path: &Path) -> Vec<Value> {
    let text = fs::read_to_string(path).unwrap_or_default();
    text.lines()
        .filter(|line| !line.is_empty())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn recorded(hooks: &str, screen: &str, until: &str) -> Vec<String> {
    let folder = repository().join("spikes/hooks-state");
    let mut events = Vec::new();
    let mut end = f64::INFINITY;
    for line in json_lines(&folder.join(screen)) {
        let at = line["ts"].as_f64().unwrap();
        if line["mark"] == until {
            end = end.min(at);
        }
        events.extend(
            titles(line["out"].as_str().unwrap_or_default())
                .into_iter()
                .map(|title| (at, title)),
        );
    }
    assert!(end.is_finite(), "{screen} has no mark {until}");
    let ran = json_lines(&folder.join(hooks));
    events.extend(ran.iter().filter_map(|line| {
        let payload = if line["payload"].is_object() {
            &line["payload"]
        } else {
            line
        };
        Some((line["ts"].as_f64()?, known_hook(payload)?))
    }));
    events.retain(|(at, _)| *at < end);
    events.sort_by(|one, other| one.0.total_cmp(&other.0));
    let mut title = String::new();
    events
        .into_iter()
        .map(|(_, event)| event)
        .filter(|event| {
            HOOKS.contains(&event.as_str())
                || std::mem::replace(&mut title, event.clone()) != *event
        })
        .collect()
}

fn play<Story: Future<Output = ()> + 'static>(
    test: &str,
    story: impl FnOnce(Rc<Town>) -> Story + 'static,
) {
    if !isolate::enter_test(test) {
        return;
    }
    let world = World::new(&Config::default());
    fs::copy(built("sim-stand-in"), world.root().join("bin/claude")).unwrap();
    let mut pool = LocalPool::new();
    let stage = Stage::new(world, &pool, 1);
    let town = Rc::new(Town::new(&stage, &Rc::default()));
    let mut joined = joins(&stage);
    let host = Rc::clone(&town);
    stage.play(async move {
        while let Some((link, mut said)) = joined.next().await {
            let hello = said.next().await.unwrap().body;
            assert_eq!(hello["role"], "claude");
            let life = claude::live(Rc::clone(&host), link, said, hello);
            host.stage.play(life);
        }
    });
    let ended = stage.run(&mut pool, Duration::from_hours(1), story(town));
    assert!(ended.is_ok(), "the story did not end");
}

fn long_work(town: &Town) -> &'static str {
    let text = "make the page";
    town.give(YOU, "1", Kind::Prompt, text, vec![Act::Work(60, 61)]);
    text
}

#[test]
fn sim22_a_turn_runs_its_hooks_and_titles_in_the_recorded_order() {
    play(
        "sim22_a_turn_runs_its_hooks_and_titles_in_the_recorded_order",
        |town| async move {
            let session = Session::start(&town, &[]);
            let seen = session.watch();
            session.ready().await;
            session.press(b"say hi\r");
            session
                .until("end of the turn", |session| session.heard("Stop") == 1)
                .await;
            town.stage.after(Duration::from_secs(1)).await;
            assert_eq!(
                *seen.borrow(),
                recorded("log.run1.jsonl", "screen.jsonl", "type2")
            );
        },
    );
}

#[test]
fn sim22_escape_in_a_tool_ends_the_turn_as_recorded() {
    play(
        "sim22_escape_in_a_tool_ends_the_turn_as_recorded",
        |town| async move {
            let session = Session::start(&town, &[]);
            let seen = session.watch();
            session.ready().await;
            session.press(format!("{}\r", long_work(&town)).as_bytes());
            session
                .until("tool", |session| session.heard("PreToolUse") == 1)
                .await;
            session.press(b"\x1b");
            town.stage.after(Duration::from_secs(5)).await;
            let mut order = recorded("log.run4.jsonl", "screen.run4.jsonl", "end");
            order.push("Interrupt".to_owned());
            assert_eq!(*seen.borrow(), order);
        },
    );
}

#[test]
fn sim22_three_exit_keys_end_it_cleanly_from_every_state() {
    play(
        "sim22_three_exit_keys_end_it_cleanly_from_every_state",
        |town| async move {
            for (state, keys) in [
                ("idle", String::new()),
                ("a draft", "half a sent".to_owned()),
                ("mid-turn", format!("{}\r", long_work(&town))),
            ] {
                for old in ["home/hooks", "run/inbox"] {
                    drop(fs::remove_file(town.stage.world.borrow().root().join(old)));
                }
                let session = Session::start(&town, &[]);
                session.ready().await;
                session.press(keys.as_bytes());
                town.stage.after(Duration::from_secs(10)).await;
                let begun = town.stage.now();
                for _ in 0..3 {
                    session.press(b"\x03");
                    town.stage.after(Duration::from_millis(100)).await;
                }
                session
                    .until("exit", |session| session.terminal.exit.borrow().is_some())
                    .await;
                let took = town.stage.now() - begun;
                assert!(took < Duration::from_millis(2200), "{state}: {took:?}");
                let exit = session.terminal.exit.borrow().clone().unwrap();
                assert_eq!(exit["exit_code"], 0, "{state}");
                let hooks = session.hooks();
                let last = hooks.last().unwrap();
                assert_eq!(last["hook_event_name"], "SessionEnd", "{state}");
                assert_eq!(last["reason"], "prompt_input_exit", "{state}");
            }
        },
    );
}

fn peer_origin(line: &Value) -> Option<&Value> {
    [&line["origin"], &line["attachment"]["origin"]]
        .into_iter()
        .find(|origin| origin["kind"] == "peer")
}

fn given(transcript: &[Value]) -> Vec<String> {
    let given = transcript.iter().filter_map(|line| {
        if let Some(origin) = peer_origin(line) {
            return origin["msg_id"].as_str();
        }
        let text = if line["type"] == "user" {
            &line["message"]["content"]
        } else {
            &line["attachment"]["prompt"]
        };
        text.as_str()
    });
    given.map(str::to_owned).collect()
}

fn fixture(name: &str) -> PathBuf {
    repository()
        .join("crates/agents/tests/fixtures/inbox")
        .join(name)
}

#[test]
fn sim23_equal_notes_are_dropped_as_recorded() {
    play(
        "sim23_equal_notes_are_dropped_as_recorded",
        |town| async move {
            let recording = json_lines_of_one(&fixture("2.1.316/repeats.json"));
            let session = Session::start(&town, &[]);
            session.ready().await;
            let begun = town.stage.now();
            for operation in recording["operations"].as_array().unwrap() {
                let at = begun + Duration::from_millis(operation["atMs"].as_u64().unwrap());
                town.stage.after(at.saturating_sub(town.stage.now())).await;
                match operation["nativePrompt"].as_str() {
                    Some(text) => session.press(format!("{text}\r").as_bytes()),
                    None => session.write_notes(&[operation["envelope"].clone()]),
                }
            }
            town.stage.after(Duration::from_mins(1)).await;
            let observed = recording["observedTranscript"].as_array().unwrap();
            let expected: Vec<&str> = observed
                .iter()
                .map(|line| line["msg_id"].as_str().or(line["text"].as_str()).unwrap())
                .collect();
            assert_eq!(given(&session.transcript()), expected);
        },
    );
}

fn json_lines_of_one(path: &Path) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn note(id: u32, text: &str) -> Value {
    json!({
        "msgV": 1, "msg_id": format!("00000000-0000-4000-8000-{id:012x}"), "type": "user", "priority": "next",
        "message": {"role": "user", "content": text}, "from": "uds:/tmp/rupd",
    })
}

#[test]
fn sim23_a_repeat_past_the_window_is_a_second_turn() {
    play(
        "sim23_a_repeat_past_the_window_is_a_second_turn",
        |town| async move {
            let recording = json_lines_of_one(&fixture("2.1.358/repeats.json"));
            let session = Session::start(&town, &[]);
            session.ready().await;
            for (number, row) in (0..).zip(recording["rows"].as_array().unwrap()) {
                let case = row["case"].as_str().unwrap();
                let text = format!("case {number}");
                let second = if case.contains("same uuid") { 0 } else { 1 };
                if row["firstRefused"] == false {
                    session.write_notes(&[note(number * 2, &text)]);
                }
                let after = Duration::from_millis(row["secondAfterMs"].as_u64().unwrap());
                town.stage.after(after).await;
                session.write_notes(&[note(number * 2 + second, &text)]);
                town.stage.after(Duration::from_secs(20)).await;
                let transcript = session.transcript();
                let turns = transcript
                    .iter()
                    .filter(|line| peer_origin(line).is_some() && line.to_string().contains(&text));
                assert_eq!(turns.count() as u64, row["turns"], "{case}");
            }
        },
    );
}

#[test]
fn sim23_a_note_is_a_turn_when_idle_and_an_attachment_mid_turn() {
    play(
        "sim23_a_note_is_a_turn_when_idle_and_an_attachment_mid_turn",
        |town| async move {
            let session = Session::start(&town, &[]);
            session.ready().await;
            let text = long_work(&town);
            session.write_notes(&[note(7, text)]);
            session
                .until("tool", |session| session.heard("PreToolUse") == 1)
                .await;
            session.write_notes(&[note(8, "say only BRAVO")]);
            town.stage.after(Duration::from_mins(3)).await;
            let ours = session.transcript();
            let ours = ours.iter().filter(|line| peer_origin(line).is_some());
            let real = json_lines(&fixture("2.1.302/transcript.jsonl"));
            let real = real.iter().filter(|line| peer_origin(line).is_some());
            let shape = |line: &Value| {
                let wraps = line["message"]["content"]
                    .as_str()
                    .map(|text| text.starts_with("Another Claude session sent a message:\n"));
                json!([
                    line["type"],
                    line["isMeta"],
                    line["turnOrigin"],
                    line["message"]["role"],
                    wraps,
                    line["attachment"]["type"],
                    line["attachment"]["commandMode"],
                ])
            };
            assert_eq!(
                ours.map(shape).collect::<Vec<_>>(),
                real.map(shape).collect::<Vec<_>>()
            );
        },
    );
}

#[test]
fn sim22_it_resumes_a_session_it_knows_and_no_other() {
    play(
        "sim22_it_resumes_a_session_it_knows_and_no_other",
        |town| async move {
            let session = Session::start(&town, &[]);
            session.ready().await;
            session.press(b"say hi\r");
            session
                .until("end of the turn", |session| session.heard("Stop") == 1)
                .await;
            let known = session.hooks()[0]["session_id"]
                .as_str()
                .unwrap()
                .to_owned();
            for (id, starts) in [(&*known, 1), ("none", 0)] {
                for old in ["home/hooks", "run/inbox"] {
                    drop(fs::remove_file(session.root.join(old)));
                }
                let again = Session::start(&town, &["--resume", id]);
                town.stage.after(Duration::from_secs(10)).await;
                let started = again.heard("SessionStart");
                assert_eq!(started, starts, "{id}");
                let code = again
                    .terminal
                    .exit
                    .borrow()
                    .as_ref()
                    .map(|exit| exit["exit_code"].clone());
                assert_eq!(code, (id == "none").then(|| 1.into()), "{id}");
                let hooks = again.hooks();
                let sees = hooks
                    .iter()
                    .map(|hook| (&hook["session_id"], &hook["source"]));
                assert!(
                    sees.into_iter()
                        .all(|seen| seen == (&known.clone().into(), &"resume".into()))
                );
            }
        },
    );
}
