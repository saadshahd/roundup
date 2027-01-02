#![allow(dead_code)]

use futures::executor::LocalPool;
use serde_json::Value;
use sim::app::App;
use sim::engine::{Engine, Team};
use sim::stage::Stage;
use sim::town::{self, Habits, Town};
use sim::{Config, World, isolate};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

pub fn built(name: &str) -> PathBuf {
    let own = std::env::current_exe().unwrap();
    let mut above = own.ancestors().map(|above| above.join(name));
    above
        .find(|path| path.is_file())
        .unwrap_or_else(|| panic!("build {name} first"))
}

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

pub fn play<Story: Future<Output = ()> + 'static>(
    test: &str,
    programs: &[&str],
    story: impl FnOnce(Rc<Town>) -> Story + 'static,
) {
    if !isolate::enter_test(test) {
        return;
    }
    let world = World::new(&Config::default());
    for program in programs {
        fs::copy(
            built("sim-stand-in"),
            world.root().join("bin").join(program),
        )
        .unwrap();
    }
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
