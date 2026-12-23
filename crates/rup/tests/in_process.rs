#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

#[path = "common/served.rs"]
mod common;
#[path = "common/daemon_run.rs"]
mod daemon_run;
#[path = "common/output.rs"]
mod output;
#[path = "common/stand_in.rs"]
mod stand_in;

mod a3308;
mod a8473o;
mod actions;
mod attachment;
mod b9724_slow_door;
mod bridge;
mod cli;
mod cross_project_todo;
mod environment;
mod fork;
mod i11;
mod i12;
mod i14;
mod i16;
mod i20;
mod machine;
mod ping;
mod sp8684a_spooled_line;
mod tp11049c;
mod wl10755f;
mod x14;
mod xm12;
mod xm29;

#[test]
fn l89_every_test_file_runs_in_a_program() {
    let programs = [
        include_str!("../Cargo.toml"),
        include_str!("in_process.rs"),
        include_str!("real_daemon.rs"),
    ]
    .concat();
    for entry in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/tests")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "rs") {
            let name = path.file_stem().unwrap().to_str().unwrap();
            assert!(
                programs.contains(&format!("\nmod {name};"))
                    || programs.contains(&format!("\nname = \"{name}\"\n")),
                "no program runs tests/{name}.rs: add `mod {name};` to tests/in_process.rs or tests/real_daemon.rs"
            );
        }
    }
}
