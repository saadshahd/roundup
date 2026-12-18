#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(clippy::disallowed_methods)]
#[path = "support/left.rs"]
mod left;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use left::left;

#[test]
fn amg12_a_new_daemon_ends_what_an_earlier_run_of_its_project_left() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let data = data.path().canonicalize().unwrap();
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let start = |socket: &str| {
        rupd_harness::start(&bin, dir.path(), true, |cmd| {
            cmd.env("ROUNDUP_DATA_DIR", &data)
                .env("RUPD_SOCKET", dir.path().join(socket));
        })
    };
    let earlier = start("3-roundup-61655.sock");
    let project = rupd::data::project_data(&data, dir.path()).unwrap();
    let orphan = left(
        dir.path(),
        &[
            ("ROUNDUP_AGENT", "192".as_ref()),
            ("RUPD_SOCKET", earlier.socket.as_os_str()),
            ("ROUNDUP_PROJECT_DATA", project.as_os_str()),
        ],
    );
    let unmarked = left(dir.path(), &[]);
    drop(earlier);
    assert!(
        orphan.runs(),
        "the earlier run's end leaves its Agent's process"
    );

    let _later = start("1-roundup-80249.sock");
    let until = Instant::now() + Duration::from_secs(5);
    while orphan.runs() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !orphan.runs(),
        "a new Daemon of the Project ends what its earlier run left within 5 s"
    );
    assert!(unmarked.runs(), "an unmarked process keeps running");
}
