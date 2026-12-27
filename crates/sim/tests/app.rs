#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use futures::StreamExt as _;
use futures::executor::LocalPool;
use serde_json::{Value, json};
use sim::app::{App, Failure};
use sim::core::Core;
use sim::link::joins;
use sim::stage::Stage;
use sim::trace::Trace;
use sim::{Config, World, isolate};
use std::cell::RefCell;
use std::os::unix::fs::symlink;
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

            assert!(app.quit().await && !app.quit().await);
            stage.after(Duration::from_millis(10)).await;
            assert_eq!(app.pid(), None);
            assert!(!app.gave_up());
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
