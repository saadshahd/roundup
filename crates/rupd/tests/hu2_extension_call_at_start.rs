#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

fn write_ext(extensions: &std::path::Path, folder: &str, permissions: &[&str]) {
    let dir = extensions.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({ "name": folder, "module": "index.mjs", "permissions": permissions });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    let module = r#"import { writeFileSync } from "node:fs";
const at = (file) => new URL(file, import.meta.url);
export async function register(on, hello, $) {
  const seen = { onIsFunction: typeof on === "function", hello: hello && typeof hello === "object" && hello.t === "hello" };
  try {
    seen.listed = await $.todos.list({});
  } catch (error) {
    seen.refused = error.code;
  }
  writeFileSync(at("seen.json"), JSON.stringify(seen));
  on("action", { name: "after", label: "After" }, async () => ({ done: true }));
}
"#;
    std::fs::write(dir.join("index.mjs"), module).unwrap();
}

async fn seen(permissions: &[&str]) -> Value {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let project = base.join("proj");
    let home = base.join("home");
    let extensions = home.join(".roundup/extensions");
    std::fs::create_dir_all(&project).unwrap();
    std::fs::create_dir_all(&extensions).unwrap();
    std::fs::create_dir_all(base.join("data")).unwrap();
    write_ext(&extensions, "early", permissions);
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let _daemon = rupd_harness::start(&bin, &project, true, |cmd| {
        cmd.env("HOME", &home)
            .env("ROUNDUP_SIDECAR_DIR", base.join("unused-sidecar"))
            .env("CLAUDE_CONFIG_DIR", base.join("config"))
            .env("ROUNDUP_DATA_DIR", base.join("data"));
    });
    let file = extensions.join("early/seen.json");
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        if let Ok(text) = std::fs::read_to_string(&file) {
            return serde_json::from_str(&text).unwrap();
        }
    }
    panic!("register never finished");
}

#[tokio::test]
async fn hu2_register_calls_roundup_through_its_third_argument() {
    let seen = seen(&["todos"]).await;
    assert!(seen.get("listed").is_some(), "{seen}");
    assert!(seen.get("refused").is_none(), "{seen}");
}

#[tokio::test]
async fn hu2_register_keeps_on_and_hello() {
    let seen = seen(&["todos"]).await;
    assert_eq!(seen["onIsFunction"], true);
    assert_eq!(seen["hello"], true);
}

#[tokio::test]
async fn hu2_a_call_during_register_meets_the_same_gates() {
    let seen = seen(&[]).await;
    assert!(seen.get("listed").is_none(), "{seen}");
    assert!(seen.get("refused").is_some(), "{seen}");
}
