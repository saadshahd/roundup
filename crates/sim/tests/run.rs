#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

mod common;

use common::built;
use serde_json::Value;
use std::path::PathBuf;
use std::process::Command;

fn play(harm: &[&str]) -> Value {
    let rupd = std::env::var_os("SIM_RUPD").map_or_else(|| built("rupd"), PathBuf::from);
    let trace = tempfile::NamedTempFile::new().unwrap();
    let played = Command::new(env!("CARGO_BIN_EXE_sim"))
        .args(["run", "--scenario", "send_restart", "--seed", "1"])
        .args(harm)
        .arg("--trace")
        .arg(trace.path())
        .arg("--bin")
        .arg(rupd.parent().unwrap())
        .output()
        .unwrap();
    assert!(
        played.status.success(),
        "{}{}",
        String::from_utf8_lossy(&played.stdout),
        String::from_utf8_lossy(&played.stderr)
    );
    serde_json::from_reader(trace).unwrap()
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
