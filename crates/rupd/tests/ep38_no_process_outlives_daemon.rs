use crate::attested::Attested;
use serde_json::json;
use std::path::PathBuf;
use std::time::Duration;

const MODULE: &str = r#"import { writeFileSync } from "node:fs";
const at = (file) => new URL(file, import.meta.url);
export function register(on) {
  writeFileSync(at("pid"), String(process.pid));
  setInterval(() => {}, 1000);
  on("action", { name: "shipped.noop", label: "Noop" }, async () => {});
}
"#;

struct Fx {
    daemon: Attested,
    dir: PathBuf,
    pid: String,
    _root: tempfile::TempDir,
}

impl Fx {
    async fn started() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let dir = base.join("home/.roundup/extensions/shipped");
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = json!({ "name": "shipped", "module": "index.mjs", "permissions": [], "uses": ["service"] });
        std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.join("index.mjs"), MODULE).unwrap();
        let daemon = Attested::start(&base, "proj", |_| {});
        daemon.capabilities("shipped", |_| true).await;
        daemon.set_on("shipped", true).await;
        let pid = crate::attested::written_text(&dir.join("pid")).await;
        Self {
            daemon,
            dir,
            pid,
            _root: root,
        }
    }

    fn alive(&self) -> bool {
        std::process::Command::new("kill")
            .args(["-0", &self.pid])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }

    async fn gone_within_five_seconds(&self) -> bool {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..100 {
            if !self.alive() {
                return true;
            }
            tick.tick().await;
        }
        false
    }
}

#[tokio::test]
async fn ep38_a_killed_daemon_leaves_no_extension_process() {
    let mut fx = Fx::started().await;
    assert!(fx.alive());
    fx.daemon.kill();
    assert!(
        fx.gone_within_five_seconds().await,
        "{} lives",
        fx.dir.display()
    );
}

#[tokio::test]
async fn ep38_a_clean_stop_leaves_no_extension_process() {
    let fx = Fx::started().await;
    let stopped = std::process::Command::new("kill")
        .args(["-TERM", &fx.daemon.rupd.child.id().to_string()])
        .status();
    assert!(stopped.unwrap().success());
    assert!(fx.gone_within_five_seconds().await);
}

#[tokio::test]
async fn ep38_a_restart_still_follows_the_process_ending() {
    let fx = Fx::started().await;
    let killed = std::process::Command::new("kill")
        .args(["-9", &fx.pid])
        .status();
    assert!(killed.unwrap().success());
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        let now = std::fs::read_to_string(fx.dir.join("pid")).unwrap_or_default();
        if now != fx.pid && !now.is_empty() {
            return;
        }
        tick.tick().await;
    }
    panic!("the Extension never started again");
}
