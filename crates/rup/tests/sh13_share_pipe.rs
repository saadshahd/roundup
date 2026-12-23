#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::process::{Command, Stdio};

fn share_pipe(socket: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rup"));
    command
        .arg("share-pipe")
        .env("RUPD_SOCKET", socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[test]
#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
fn sh13_a_peer_key_reaches_rupd() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let daemon = std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        let mut got = Vec::new();
        conn.read_to_end(&mut got).unwrap();
        conn.write_all(b"\x00answer\xff").unwrap();
        drop(conn);
        listener.set_nonblocking(true).unwrap();
        (got, listener.accept().is_err())
    });
    let mut child = share_pipe(&socket)
        .env("TAILCAT_PEER_KEY", "nodekey:abc")
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"hello\x00\xfe").unwrap();
    drop(stdin);
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(out.stdout, b"\x00answer\xff");
    let (got, no_second) = daemon.join().unwrap();
    assert!(no_second);
    assert_eq!(got, b"{\"peer\":\"nodekey:abc\"}\nhello\x00\xfe");
}

#[test]
fn sh13_no_peer_key_opens_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    listener.set_nonblocking(true).unwrap();
    for key in [None, Some("")] {
        let mut command = share_pipe(&socket);
        command.env_remove("TAILCAT_PEER_KEY");
        if let Some(key) = key {
            command.env("TAILCAT_PEER_KEY", key);
        }
        let out = command.spawn().unwrap().wait_with_output().unwrap();
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("TAILCAT_PEER_KEY"));
        assert!(listener.accept().is_err());
    }
}
