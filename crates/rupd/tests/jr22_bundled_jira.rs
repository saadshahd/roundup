#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/attested.rs"]
mod attested;

use attested::Attested;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

struct Home {
    base: PathBuf,
    _root: tempfile::TempDir,
}

fn write_bundle(bundle: &Path) {
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/jira/rup-extension.json");
    let dir = bundle.join("extensions/jira");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::copy(manifest, dir.join("rup-extension.json")).unwrap();
    std::fs::write(dir.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(dir.join("dist/index.js"), "export function register() {}\n").unwrap();
}

impl Home {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        std::fs::create_dir_all(base.join("home/.roundup/extensions")).unwrap();
        write_bundle(&base.join("bundle"));
        Self { base, _root: root }
    }

    fn project(&self, name: &str) -> Attested {
        Attested::start(&self.base, name, |command| {
            command.env(
                "ROUNDUP_BUNDLED_EXTENSIONS",
                self.base.join("bundle/extensions"),
            );
        })
    }
}

async fn listed(project: &Attested) -> Value {
    let user = project.user().await;
    let rows = user.request("extension.list", Value::Null).await.unwrap();
    let rows = rows.as_array().unwrap();
    rows.iter()
        .find(|row| row["dir"] == "jira")
        .unwrap()
        .clone()
}

#[tokio::test]
async fn jr22_bundled_jira_is_off_until_turned_on() {
    let home = Home::new();
    let a = home.project("a");
    let b = home.project("b");

    assert_eq!(a.settings("jira").await["on"], false);
    let listed = listed(&a).await;
    assert_eq!(listed["source"], "bundled");
    assert_eq!(listed["on"], false);
    assert_eq!(a.capabilities("jira", |_| true).await["switch"], true);
    assert!(!a.has_mode_node("jira").await);

    assert_eq!(a.set_on("jira", true).await, json!({"waiting": []}));
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        if a.has_mode_node("jira").await {
            break;
        }
    }
    assert!(a.has_mode_node("jira").await);
    b.settings("jira").await;
    assert!(!b.has_mode_node("jira").await);
}
