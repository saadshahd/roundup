#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(clippy::disallowed_methods)]

use agents::guard::{Kill, Live, Source};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

#[test]
fn amg1_reparented_child_is_marked_by_its_environment() {
    let script = "echo $$; setsid sleep 30 >/dev/null 2>&1 </dev/null & echo $!; read _; \
                  setsid sleep 30 >/dev/null 2>&1 </dev/null & echo $!; read _";
    let mut outer = Command::new("sh")
        .args(["-c", &format!("exec 3<&0; sh -c '{script}' <&3 &")])
        .env("ROUNDUP_AGENT", "amg1-agent")
        .env("RUPD_SOCKET", "/amg1/own.sock")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = outer.stdin.take().unwrap();
    let mut out = BufReader::new(outer.stdout.take().unwrap());
    let mut pid = || {
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        line.trim().parse::<u32>().unwrap()
    };
    let root = pid();
    let child = pid();
    outer.wait().unwrap();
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
    stdin.write_all(b"\n").unwrap();
    stdin.flush().unwrap();
    let third = pid();
    let second = live.sample().readings;
    assert!(
        second.iter().any(|r| r.pid == child) && second.iter().any(|r| r.pid == third),
        "the child is read with a third marked process listed"
    );
    drop(stdin);
    while Command::new("kill")
        .args(["-0", &root.to_string()])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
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
