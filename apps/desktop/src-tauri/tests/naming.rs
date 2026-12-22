//! Global preferences remain available before opening any Project.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use desktop::{AppState, Config};
use serde_json::json;

#[tokio::test]
async fn u4688a_global_naming_without_a_project_survives_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::locate(None, &dir.path().join("roundup"), dir.path(), 1).unwrap();
    config.data_dir = Some(dir.path().join("data"));
    let settings = json!({"automaticRenaming":false,"namingGuide":"役割\n動作-対象"});
    let app = AppState::new(config.clone());
    app.rpc("", "daemon.setNaming", settings.clone())
        .await
        .unwrap();
    drop(app);
    let reopened = AppState::new(config);
    assert_eq!(
        reopened
            .rpc("", "daemon.getNaming", serde_json::Value::Null)
            .await
            .unwrap(),
        settings
    );
    assert!(
        reopened
            .rpc(
                "",
                "daemon.setNaming",
                json!({"automaticRenaming":true,"namingGuide":" \n "})
            )
            .await
            .is_err()
    );
    assert_eq!(
        reopened
            .rpc("", "daemon.getNaming", serde_json::Value::Null)
            .await
            .unwrap(),
        settings
    );
}

#[tokio::test]
async fn a7505b_automatic_reports_without_a_project_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let mut config = Config::locate(None, &dir.path().join("roundup"), dir.path(), 1).unwrap();
    config.data_dir = Some(dir.path().join("data"));
    let app = AppState::new(config.clone());
    let read = app
        .rpc("", "daemon.getReporting", serde_json::Value::Null)
        .await;
    assert_eq!(read.unwrap(), json!({"automaticReports":false}));
    let on = json!({"automaticReports":true});
    app.rpc("", "daemon.setReporting", on.clone())
        .await
        .unwrap();
    drop(app);
    let reopened = AppState::new(config)
        .rpc("", "daemon.getReporting", serde_json::Value::Null)
        .await;
    assert_eq!(reopened.unwrap(), on);
}
