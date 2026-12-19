#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(clippy::disallowed_methods)]

use agents::guard::{Kill, Live, Source};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Command, Stdio};

/// AMG1b: the outer `sh` exits at once, so the inner one, which starts the `sleep`s, leaves the
/// test process's descent (AMG5). Each line on its stdin starts one more marked `sleep`; the end
/// of stdin ends it.
const AGENT: &str = r#"exec 3<&0
sh -c 'echo $$
while :; do
  setsid sleep 30 >/dev/null 2>&1 </dev/null & echo $!
  read _ <&3 || exit 0
done' &"#;

#[test]
fn amg1_reparented_child_is_marked_by_its_environment() {
    let mut outer = Command::new("sh")
        .args(["-c", AGENT])
        .env("ROUNDUP_AGENT", "amg1-agent")
        .env("RUPD_SOCKET", "/amg1/own.sock")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = outer.stdin.take().unwrap();
    let mut stdout = BufReader::new(outer.stdout.take().unwrap());
    outer.wait().unwrap();
    let mut pid = || {
        let mut line = String::new();
        stdout.read_line(&mut line).unwrap();
        line.trim().parse::<u32>().unwrap()
    };
    let root = pid();
    let child = pid();
    let mut live = Live::new(
        vec!["/amg1/own.sock".into()],
        None,
        move || HashSet::from([root]),
        HashSet::new,
        HashSet::new,
        "/amg1/data".into(),
        std::time::Duration::from_secs(600),
    );
    let read =
        |live: &mut Live| -> Vec<u32> { live.sample().readings.iter().map(|r| r.pid).collect() };
    let two = read(&mut live);
    writeln!(stdin, "again").unwrap();
    let third = pid();
    let three = read(&mut live);
    drop(stdin);
    stdout.into_inner().read_to_end(&mut Vec::new()).unwrap();
    let found = live.sample().readings;
    for pid in found.iter().map(|r| r.pid).chain([child, third]) {
        live.end(pid, Kill::Force);
    }
    assert!(two.contains(&child), "the child is read with two listed");
    assert!(
        three.contains(&child) && three.contains(&third),
        "the child is read with a third marked one listed"
    );
    let r = found
        .iter()
        .find(|r| r.pid == child)
        .expect("the reparented sleep is read");
    assert_eq!(r.agent.as_deref(), Some("amg1-agent"));
}
