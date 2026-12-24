#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use desktop::{Config, build};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use tauri::ipc::InvokeBody;
use tauri::test::{INVOKE_KEY, get_ipc_response, mock_builder, mock_context, noop_assets};
use tauri::webview::InvokeRequest;
use tauri::{WebviewUrl, WebviewWindowBuilder};

fn gh_status(path_dirs: &[&Path]) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::locate(None, Path::new("/unused/roundup"), dir.path(), 1).unwrap();
    config.data_dir = Some(dir.path().join("data"));
    config.search_path = std::env::join_paths(path_dirs).unwrap();
    config.binary_bound = std::time::Duration::from_millis(500);
    config.binary_late_bound = std::time::Duration::from_millis(1000);
    let app = build(mock_builder(), config, None, |_, _| panic!("no launch"))
        .build(mock_context(noop_assets()))
        .unwrap();
    let window = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default())
        .build()
        .unwrap();
    get_ipc_response(
        &window,
        InvokeRequest {
            cmd: "gh_status".into(),
            callback: tauri::ipc::CallbackFn(0),
            error: tauri::ipc::CallbackFn(1),
            url: "tauri://localhost".parse().unwrap(),
            body: InvokeBody::Json(json!({})),
            headers: Default::default(),
            invoke_key: INVOKE_KEY.into(),
        },
    )
    .unwrap()
    .deserialize()
    .unwrap()
}

fn fake_gh(body: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let gh = dir.path().join("gh");
    std::fs::write(&gh, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&gh, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

#[test]
fn s6b_gh_status_reports_signed_in_from_the_exit_status() {
    let signed_in = fake_gh(r#"[ "$1 $2" = "auth status" ]"#);
    let signed_out = fake_gh("exit 1");
    assert_eq!(gh_status(&[signed_in.path()]), json!({"signedIn": true}));
    assert_eq!(gh_status(&[signed_out.path()]), json!({"signedIn": false}));
}

#[test]
fn s6b_gh_status_is_null_without_gh_and_pending_past_the_bound() {
    let empty = tempfile::tempdir().unwrap();
    let held = tempfile::tempdir().unwrap();
    let pipe = held.path().join("held");
    assert!(
        std::process::Command::new("mkfifo")
            .arg(&pipe)
            .status()
            .unwrap()
            .success()
    );
    let silent = fake_gh(&format!(
        "PATH=/usr/bin:/bin exec sleep 2 > '{}'",
        pipe.display()
    ));
    let ends_with_the_sleep = agents::lane::thread("s6b-fifo", move || {
        std::io::Read::read_to_end(&mut std::fs::File::open(pipe).unwrap(), &mut Vec::new())
            .unwrap();
    })
    .unwrap();
    assert_eq!(gh_status(&[empty.path()]), Value::Null);
    assert_eq!(gh_status(&[silent.path()]), json!({"signedIn": null}));
    ends_with_the_sleep.join().unwrap();
}

#[test]
fn s6b_gh_status_returns_no_output_text() {
    let chatty = fake_gh("echo 'Logged in as someone (token: ghp_secret)'; echo 'github.com' >&2");
    assert_eq!(gh_status(&[chatty.path()]), json!({"signedIn": true}));
}
