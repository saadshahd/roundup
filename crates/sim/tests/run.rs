#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;

use common::built;
use serde_json::Value;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::{Command, Output};

fn sim(scenario: &str, words: &[&str], more: &[&OsStr]) -> Output {
    let rupd = std::env::var_os("SIM_RUPD").map_or_else(|| built("rupd"), PathBuf::from);
    Command::new(env!("CARGO_BIN_EXE_sim"))
        .args(words)
        .args(["--scenario", scenario, "--bin"])
        .arg(rupd.parent().unwrap())
        .args(more)
        .output()
        .unwrap()
}

fn played(scenario: &str, harm: &[&str]) -> (Output, Value) {
    let trace = tempfile::NamedTempFile::new().unwrap();
    let words = [&["run", "--seed", "1"], harm].concat();
    let ended = sim(
        scenario,
        &words,
        &["--trace".as_ref(), trace.path().as_ref()],
    );
    let day = serde_json::from_reader(trace);
    let day = day.unwrap_or_else(|error| {
        panic!("{error}: {}", String::from_utf8_lossy(&ended.stderr));
    });
    (ended, day)
}

fn play(harm: &[&str]) -> Value {
    let (ended, day) = played("send_restart", harm);
    let said = String::from_utf8_lossy(&ended.stdout);
    assert!(ended.status.success(), "{said}");
    day
}

fn findings(played: &Value) -> Vec<(&Value, &Value, &Value)> {
    let orders = played["orders"].as_array().unwrap();
    orders
        .iter()
        .map(|order| (&order["to"], &order["text"], &order["verdict"]))
        .collect()
}

#[test]
fn sim24_one_seed_plays_one_day() {
    let first = play(&[]);
    let again = play(&[]);
    assert_eq!(first["effects"], again["effects"]);
    assert_eq!(findings(&first), findings(&again));
}

#[test]
fn sim24_no_order_is_lost_when_the_daemon_stops_at_an_effect() {
    for harm in [
        ["--at", "1500", "--fault", "kill-before"],
        ["--at", "2500", "--fault", "quit"],
    ] {
        let played = play(&harm);
        assert_ne!(
            played["fault"], "the moment for the stop never came",
            "{harm:?}"
        );
    }
}

#[test]
fn sim25_five_stories_together_give_every_kind_of_order() {
    let kinds = |story| -> BTreeSet<String> {
        let day = played(story, &[]).1;
        let orders = day["orders"].as_array().unwrap();
        let kinds = orders.iter().map(|order| order["kind"].as_str().unwrap());
        kinds.map(str::to_owned).collect()
    };
    let seen = std::thread::scope(|scope| {
        let plays = ["send_restart", "questions", "urgent", "ask_bar", "wakes"]
            .map(|story| scope.spawn(move || kinds(story)));
        plays.map(|play| play.join().unwrap())
    });
    let seen: BTreeSet<String> = seen.into_iter().flatten().collect();
    let all = [
        "Answer", "Ask", "First", "Note", "Prompt", "Question", "Report", "Urgent", "Wake",
    ];
    assert_eq!(seen, all.map(str::to_owned).into());
}

#[test]
fn sim26_a_sweep_plays_every_harm_at_each_chosen_moment() {
    let out = tempfile::tempdir().unwrap();
    let words = ["sweep", "--faults", "kill-before,quit", "--every", "100000"];
    let said = sim(
        "send_restart",
        &words,
        &["--out".as_ref(), out.path().as_ref()],
    )
    .stdout;
    let said = String::from_utf8(said).unwrap();
    for line in [
        "kill-before: 1 runs, 0 broken",
        "quit: 1 runs, 0 broken",
        "2 runs, 0 broken",
    ] {
        assert!(said.contains(line), "{said}");
    }
}
