#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use futures::StreamExt as _;
use futures::executor::LocalPool;
use serde_json::{Value, json};
use sim::app::{AGAIN, App, CALL, CLOSE, Failure, READY, RECEIPT_CALL};
use sim::core::Core;
use sim::link::joins;
use sim::stage::Stage;
use sim::trace::Trace;
use sim::{Config, World, isolate};
use std::cell::RefCell;
use std::os::unix::fs::symlink;
use std::os::unix::net::UnixListener;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

const LIMIT: Duration = Duration::from_hours(1);

fn built(name: &str) -> PathBuf {
    let own = std::env::current_exe().unwrap();
    let mut above = own.ancestors().map(|above| above.join(name));
    above
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("build {name} first"))
}

fn world() -> (World, PathBuf) {
    let world = World::new(&Config::default());
    let root = world.root();
    let rupd = std::env::var_os("SIM_RUPD").map_or_else(|| built("rupd"), PathBuf::from);
    symlink(rupd, root.join("bin/rupd")).unwrap();
    for name in ["herdr-core", "claude"] {
        std::fs::copy(built("sim-stand-in"), root.join("bin").join(name)).unwrap();
    }
    let project = root.join("home/shop");
    let git = Command::new("git")
        .args(["init", "-q"])
        .arg(&project)
        .status();
    assert!(git.unwrap().success());
    (world, project)
}

fn has_terminal(list: &Value, id: &Value) -> bool {
    list.as_array()
        .unwrap()
        .iter()
        .any(|terminal| terminal["id"] == *id && terminal["running"] == true)
}

fn secs_const(source: &str, name: &str) -> Duration {
    let prefix = format!("pub const {name}: Duration = Duration::from_secs(");
    let line = source
        .lines()
        .find_map(|line| line.trim().strip_prefix(&prefix))
        .unwrap_or_else(|| panic!("missing {name}"));
    let secs = line
        .strip_suffix(");")
        .unwrap_or_else(|| panic!("unexpected {name} syntax: {line}"))
        .parse()
        .unwrap_or_else(|_| panic!("non-integer {name}: {line}"));
    Duration::from_secs(secs)
}

fn reopen_waits(source: &str) -> Vec<u64> {
    let start = source
        .find("pub const WAITS: [Duration; 3] = [")
        .expect("missing WAITS");
    let body = &source[start..];
    let end = body.find("];").expect("unclosed WAITS");
    body[..end]
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("Duration::from_secs(")?
                .strip_suffix("),")
        })
        .map(|secs| secs.parse().expect("integer wait"))
        .collect()
}

#[test]
fn sim21_app_bounds_match_the_real_app() {
    let config = include_str!("../../../apps/desktop/src-tauri/src/config.rs");
    let reopen = include_str!("../../../apps/desktop/src-tauri/src/reopen.rs");
    let projects = include_str!("../../../apps/desktop/src-tauri/src/projects.rs");
    assert_eq!(READY, secs_const(config, "READY_BOUND"));
    assert_eq!(CALL, secs_const(config, "CALL_BOUND"));
    assert_eq!(RECEIPT_CALL, secs_const(config, "RECEIPT_CALL_BOUND"));
    assert_eq!(CLOSE, secs_const(config, "CLOSE_BOUND"));
    assert_eq!(reopen_waits(reopen), AGAIN);
    let bound_of_rest = &projects[projects.find("fn bound_of(").expect("missing bound_of")..];
    let bound_of_end = bound_of_rest.find("\n}\n").expect("unclosed bound_of");
    let bound_of = &bound_of_rest[..bound_of_end];
    let has_line = |expected: &str| bound_of.lines().any(|line| line.trim() == expected);
    assert!(has_line(
        "\"agent.restartMode\" | \"agent.prompt\" => config.receipt_call_bound,"
    ));
    assert!(has_line(
        "\"rail.startDoor\" if params.get(\"prompt\").is_some_and(|prompt| !prompt.is_null()) => {"
    ));
    assert!(has_line("config.receipt_call_bound"));
    assert!(has_line("_ => config.call_bound,"));
}

#[test]
fn sim21_the_app_opens_roundup_again_and_its_terminals_live_on() {
    if !isolate::enter_test("sim21_the_app_opens_roundup_again_and_its_terminals_live_on") {
        return;
    }
    let (world, project) = world();
    let cwd = project.to_str().unwrap().to_owned();
    let mut pool = LocalPool::new();
    let stage = Stage::new(world, &pool, 1);
    let core = Core::new(&stage);
    let mut joined = joins(&stage);
    let (serves, player) = (Rc::clone(&core), Rc::clone(&stage));
    stage.play(async move {
        while let Some((link, mut said)) = joined.next().await {
            let hello = said.next().await.unwrap();
            assert_eq!(hello.body["role"], "core");
            player.play(Rc::clone(&serves).serve(link, hello));
        }
    });
    let trace: Rc<RefCell<Trace>> = Rc::default();
    let app = App::new(&stage, &trace, project);
    app.open();
    let story = {
        let (app, stage) = (Rc::clone(&app), Rc::clone(&stage));
        async move {
            let spawn = json!({"cwd": cwd, "command": ["sleep", "9000"], "env": {}, "cols": 80, "rows": 24});
            let id = app.ask("terminal.spawn", spawn.clone()).await.unwrap()["id"].take();
            let terminal = core.terminal("t1").unwrap();
            terminal.print("one word");
            stage.after(Duration::from_secs(2)).await;
            let read = json!({"id": id, "after": 0});
            let text = app.ask("terminal.read", read).await.unwrap()["text"].take();
            assert!(text.as_str().unwrap().contains("one word"), "{text}");

            let list = app.ask("terminal.list", Value::Null).await.unwrap();
            assert!(has_terminal(&list, &id), "{list}");
            let refused = app.ask("terminal.kill", json!({"id": "none"})).await;
            assert!(refused.is_err());
            let spawned = app.ask("terminal.spawn", spawn).await.unwrap()["id"].take();
            app.ask("terminal.kill", json!({"id": spawned}))
                .await
                .unwrap();
            stage.after(Duration::from_secs(2)).await;
            assert!(
                core.terminal("t2")
                    .is_none_or(|ended| ended.exit.borrow().is_some())
            );
            let list = app.ask("terminal.list", Value::Null).await.unwrap();
            assert!(!has_terminal(&list, &spawned), "{list}");

            let first = app.pid().unwrap();
            stage.world.borrow().signal(first, libc::SIGKILL).unwrap();
            stage.after(Duration::from_millis(10)).await;
            assert_eq!(
                app.call("daemon.ping", Value::Null).await,
                Err(Failure::Away)
            );
            app.ask("daemon.ping", Value::Null).await.unwrap();
            assert_ne!(app.pid(), Some(first));
            assert!(stage.world.borrow().alive(terminal.pid));

            let starts = app.starts();
            assert!(app.quit().await && !app.quit().await);
            stage
                .after(Duration::from_secs(AGAIN[0]) + Duration::from_secs(1))
                .await;
            assert_eq!(app.pid(), None);
            assert!(!app.gave_up());
            assert_eq!(app.starts(), starts);

            let silent = stage.world.borrow().root().join("run/silent.sock");
            let _listener = UnixListener::bind(&silent).unwrap();
            let cases = [
                ("daemon.ping", Value::Null, CALL),
                ("rail.startDoor", Value::Null, CALL),
                ("rail.startDoor", json!({"prompt": null}), CALL),
                ("rail.startDoor", json!({"prompt": "go"}), RECEIPT_CALL),
                ("agent.prompt", Value::Null, RECEIPT_CALL),
                ("agent.restartMode", Value::Null, RECEIPT_CALL),
            ];
            for (method, params, bound) in cases {
                let before = stage.now();
                let reply = app.call_at(&silent, method, params).await;
                assert_eq!(
                    reply,
                    Err(Failure::Cut(format!("no answer in {} s", bound.as_secs()))),
                    "{method}"
                );
                assert_eq!(stage.now() - before, bound, "{method}");
            }
        }
    };
    let ended = stage.run(&mut pool, LIMIT, story);
    assert!(ended.is_ok());
    let trace = trace.borrow();
    let told: Vec<_> = trace.events.iter().map(|event| &event["text"]).collect();
    assert_eq!(
        told,
        [
            "roundup is stopped dead",
            "roundup is back",
            "You quit roundup"
        ]
    );
}
