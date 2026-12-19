#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(clippy::disallowed_methods)]

use agents::guard::{Kill, Live, Source};
use std::collections::HashSet;
use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};

#[test]
fn amg1_reparented_child_is_marked_by_its_environment() {
    let mut shell = Command::new("sh")
        .args([
            "-c",
            "setsid sh -c 'sleep 30 >/dev/null 2>&1 </dev/null & echo \"$$ $!\"; read _' &",
        ])
        .env("ROUNDUP_AGENT", "amg1-agent")
        .env("RUPD_SOCKET", "/amg1/own.sock")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut line = String::new();
    BufReader::new(shell.stdout.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    let (root, child) = line.trim().split_once(' ').unwrap();
    let (root, child): (u32, u32) = (root.parse().unwrap(), child.parse().unwrap());
    shell.wait().unwrap();
    let mut live = Live::new(
        vec!["/amg1/own.sock".into()],
        None,
        move || HashSet::from([root]),
        HashSet::new,
        HashSet::new,
        "/amg1/data".into(),
        std::time::Duration::from_secs(600),
    );
    let first = live.sample().readings;
    assert!(
        first.iter().any(|r| r.pid == child),
        "the child is read in its tree"
    );
    drop(shell.stdin.take());
    std::thread::sleep(std::time::Duration::from_millis(300));
    let found = live.sample().readings;
    for r in &found {
        live.end(r.pid, Kill::Force);
    }
    let r = found
        .iter()
        .find(|r| r.pid == child)
        .expect("the reparented sleep is read");
    assert_eq!(r.agent.as_deref(), Some("amg1-agent"));
}
