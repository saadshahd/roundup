#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::io::Read;
use std::path::Path;

use serde_json::json;

#[path = "support/attested.rs"]
mod attested;

use attested::Attested;

struct Started {
    daemon: Attested,
    _project: tempfile::TempDir,
}

fn start() -> Started {
    let project = tempfile::tempdir().unwrap();
    let daemon = Attested::start_with(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        |_| {},
    );
    assert!(daemon.secret.len() == 64 && daemon.secret.bytes().all(|b| b.is_ascii_hexdigit()));
    Started {
        daemon,
        _project: project,
    }
}

async fn attest(started: &Started, secret: &str) -> Result<(), rpc::RpcError> {
    let client = rpc::Client::connect(&started.daemon.rupd.socket)
        .await
        .unwrap();
    client
        .request("app.attest", json!({ "secret": secret }))
        .await
        .map(drop)
}

#[tokio::test]
async fn ep1_a_started_rupd_attests_only_its_own_secret() {
    let first = start();
    let second = start();
    assert_ne!(first.daemon.secret, second.daemon.secret);
    attest(&first, &first.daemon.secret).await.unwrap();
    for wrong in [String::new(), "0".repeat(64), second.daemon.secret.clone()] {
        let refused = attest(&first, &wrong).await.unwrap_err();
        assert_eq!(refused.code, rpc::code::FORBIDDEN, "{wrong:?}");
    }
}

#[tokio::test]
async fn ep1_the_secret_is_logged_nowhere_and_passed_to_no_child() {
    let mut started = start();
    attest(&started, &started.daemon.secret).await.unwrap();
    let pid = started.daemon.rupd.child.id();
    let environ = std::fs::read(format!("/proc/{pid}/environ")).unwrap_or_default();
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    started.daemon.rupd.child.kill().unwrap();
    started.daemon.rupd.child.wait().unwrap();
    let mut stderr = String::new();
    started
        .daemon
        .rupd
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    let secret = started.daemon.secret.as_bytes();
    let holds = |bytes: &[u8]| bytes.windows(secret.len()).any(|w| w == secret);
    assert!(!holds(stderr.as_bytes()), "stderr holds the secret");
    assert!(!holds(&environ) && !holds(&cmdline));
    let data = started.daemon.rupd.data.as_ref().unwrap().path().to_owned();
    let mut folders = vec![data];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if let Ok(bytes) = std::fs::read(&path) {
                assert!(!holds(&bytes), "{} holds the secret", path.display());
            }
        }
    }
}
