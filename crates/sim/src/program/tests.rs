use super::Program;
use crate::link::joins;
use crate::stage::{Blow, Stage};
use crate::{Action, Class, Config, Plan, World, isolate, when};
use futures::StreamExt as _;
use futures::executor::LocalPool;
use serde_json::json;
use std::fs;
use std::future::Future;
use std::io::Write as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

const LIMIT: Duration = Duration::from_hours(1);

fn stand_in() -> PathBuf {
    let program = std::env::current_exe().unwrap();
    program
        .ancestors()
        .map(|above| above.join("sim-stand-in"))
        .find(|path| path.is_file())
        .expect("sim-stand-in above this test")
}

fn play<Story: Future<Output = ()> + 'static>(
    test: &str,
    story: impl FnOnce(Rc<Stage>, PathBuf) -> Story,
) -> bool {
    if !isolate::enter_test(&format!("program::tests::{test}")) {
        return true;
    }
    let world = World::new(&Config::default());
    let root = world.root();
    let mut pool = LocalPool::new();
    let stage = Stage::new(world, &pool, 1);
    let story = story(Rc::clone(&stage), root);
    stage.run(&mut pool, LIMIT, story).is_ok()
}

async fn body(stage: &Rc<Stage>, root: &Path) -> (Rc<Program>, impl Future<Output = i32> + use<>) {
    let mut joined = joins(stage);
    fs::copy(stand_in(), root.join("bin/claude")).unwrap();
    let mut command = stage.world.borrow().command("claude");
    let (_, ended) = stage.start(command.arg("--resume")).unwrap();
    let (link, mut said) = joined.next().await.unwrap();
    let hello = said.next().await.unwrap().body;
    assert_eq!(
        (&hello["role"], &hello["args"]),
        (&json!("claude"), &json!(["--resume"]))
    );
    let program = Rc::new(Program::new(stage, link));
    let hears = Rc::clone(&program);
    stage.play(async move { hears.hear(said).await });
    (program, async { ended.await.unwrap() })
}

#[test]
fn sim14_a_stand_in_starts_programs_listens_and_ends_as_the_world_says() {
    let test = "sim14_a_stand_in_starts_programs_listens_and_ends_as_the_world_says";
    assert!(play(test, |stage, root| async move {
        let (program, ended) = body(&stage, &root).await;
        let none = json!({});
        let second = Duration::from_secs(1);

        let echo = program.ask(&["cat"], &none, "words".to_owned(), second);
        assert_eq!(echo.await.as_deref(), Some(&b"words"[..]));

        let begun = stage.now();
        let late = program.ask(&["sleep", "60"], &none, String::new(), second);
        assert_eq!(late.await, None);
        assert!(stage.now() - begun < 2 * second);

        let inbox = root.join("run/inbox");
        let mut calls = program.listen(inbox.to_str().unwrap()).await;
        let mut call = UnixStream::connect(&inbox).unwrap();
        call.write_all(b"one\ntwo").unwrap();
        drop(call);
        let mut lines = stage.lines(calls.next().await.unwrap());
        assert_eq!(lines.next().await.as_deref(), Some(&b"one"[..]));
        assert_eq!(lines.all().await, b"two");

        let leaves = Rc::clone(&program);
        stage.play(async move { leaves.leave(3).await });
        assert_eq!(libc::WEXITSTATUS(ended.await), 3);
    }));
}

#[test]
fn sim15_a_story_sees_a_stopped_effect_and_ends_at_its_limit() {
    let test = "sim15_a_story_sees_a_stopped_effect_and_ends_at_its_limit";
    if !isolate::enter_test(&format!("program::tests::{test}")) {
        return;
    }
    let mut world = World::new(&Config::default());
    let shell = fs::canonicalize("/bin/sh").unwrap();
    let shell = shell.to_str().unwrap().to_owned();
    world.faults().target(shell.rsplit('/').next().unwrap());
    world.faults().arm(&Plan {
        classes: &[Class::Write],
        path: "home/note",
        ..Plan::new(Action::Park, when::BEFORE, 1)
    });
    let note = world.root().join("home/note");
    let mut pool = LocalPool::new();
    let stage = Stage::new(world, &pool, 1);
    let mut blows = stage.blows();
    let story = {
        let stage = Rc::clone(&stage);
        async move {
            let mut command = stage.world.borrow().command(&shell);
            let (_, ended) = stage.start(command.args(["-c", "echo x > note"])).unwrap();
            assert!(matches!(blows.next().await, Some(Blow::Parked(_))));
            assert_eq!(fs::read(&note).unwrap(), b"");
            assert_eq!(ended.await.unwrap(), 0);
            assert_eq!(fs::read(&note).unwrap(), b"x\n");
            let (one, other) = (stage.between(0..u64::MAX), stage.between(0..u64::MAX));
            assert_ne!(one, other);
        }
    };
    assert!(stage.run(&mut pool, LIMIT, story).is_ok());
    let endless = stage.after(2 * LIMIT);
    assert!(stage.run(&mut pool, LIMIT, endless).is_err());
    assert_eq!(stage.now(), LIMIT);
}
