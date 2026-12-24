#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/attested.rs"]
mod attested;

use attested::{Attested, fake_claude};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct Fx {
    daemon: Option<Attested>,
    base: PathBuf,
    _root: tempfile::TempDir,
}

fn write_ext(extensions: &Path, uses: &[&str]) {
    let dir = extensions.join("svc");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({ "name": "svc", "module": "index.mjs", "permissions": [], "uses": uses });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    let module = r#"import { appendFileSync, existsSync, readFileSync, writeFileSync } from "node:fs";
const at = (file) => new URL(file, import.meta.url);
export function register(on) {
  if (existsSync(at("refuse"))) throw new Error("no port");
  appendFileSync(at("starts"), "start\n");
  writeFileSync(at("pid"), String(process.pid));
  process.stdin.on("data", (bytes) => appendFileSync(at("stdin"), bytes));
  if (existsSync(at("ignore-stop"))) setInterval(() => {}, 1000);
  if (existsSync(at("exit-code"))) {
    const code = Number(readFileSync(at("exit-code"), "utf8"));
    setTimeout(() => process.exit(code), 300);
  }
  if (existsSync(at("killed-at-start"))) process.kill(process.pid, "SIGKILL");
  on("action", { name: "svc.noop", label: "Noop" }, async () => {});
  on("action", { name: "svc.killed", label: "Killed" }, async () => {
    process.kill(process.pid, "SIGKILL");
    await new Promise(() => {});
  });
}
"#;
    std::fs::write(dir.join("index.mjs"), module).unwrap();
}

impl Fx {
    async fn start(uses: &[&str], files: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let extensions = base.join("home/.roundup/extensions");
        write_ext(&extensions, uses);
        for (name, text) in files {
            std::fs::write(extensions.join("svc").join(name), text).unwrap();
        }
        let mut fx = Self {
            daemon: None,
            base,
            _root: root,
        };
        fx.restart_daemon();
        fx.daemon().set_on("svc", true).await;
        fx
    }

    fn restart_daemon(&mut self) {
        drop(self.daemon.take());
        let base = &self.base;
        self.daemon = Some(Attested::start(base, "proj", |command| {
            fake_claude(command, base)
        }));
    }

    fn file(&self, name: &str) -> PathBuf {
        self.base.join("home/.roundup/extensions/svc").join(name)
    }

    fn starts(&self) -> usize {
        std::fs::read_to_string(self.file("starts")).map_or(0, |text| text.lines().count())
    }

    fn pid(&self) -> String {
        std::fs::read_to_string(self.file("pid")).unwrap()
    }

    fn alive(pid: &str) -> bool {
        std::process::Command::new("kill")
            .args(["-0", pid])
            .output()
            .unwrap()
            .status
            .success()
    }

    fn kill(&self) {
        std::process::Command::new("kill")
            .args(["-9", &self.pid()])
            .output()
            .unwrap();
    }

    async fn until(&self, what: &str, mut holds: impl FnMut(&Self) -> bool) {
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        for _ in 0..1000 {
            if holds(self) {
                return;
            }
            tick.tick().await;
        }
        panic!("{what} never held; node: {:?}", self.node().await);
    }

    fn daemon(&self) -> &Attested {
        self.daemon.as_ref().unwrap()
    }

    async fn node(&self) -> Option<Value> {
        let tree = self.daemon().tree().await;
        tree.into_iter().find(|node| node["id"] == "ext:svc")
    }

    async fn reads(&self, line: &str) {
        let mut tick = tokio::time::interval(Duration::from_millis(20));
        for _ in 0..1000 {
            if self
                .node()
                .await
                .is_some_and(|node| node["supervision"].as_str().is_some_and(|got| got == line))
            {
                return;
            }
            tick.tick().await;
        }
        panic!("the node never read {line:?}: {:?}", self.node().await);
    }

    async fn supervise(&self, method: &str) -> Result<Value, rpc::RpcError> {
        self.daemon()
            .app()
            .await
            .request(method, json!({ "dir": "svc" }))
            .await
    }
}

#[tokio::test]
async fn ep14_a_killed_service_restarts_after_1_s_then_2_s() {
    let fx = Fx::start(&["service"], &[]).await;
    fx.until("its first start", |fx| fx.starts() == 1).await;
    fx.reads("Running").await;
    for (start, least, most) in [(2, 1.0, 1.9), (3, 2.0, 2.9)] {
        let killed = Instant::now();
        fx.kill();
        fx.until("its restart", |fx| fx.starts() == start).await;
        let waited = killed.elapsed().as_secs_f64();
        assert!((least..most).contains(&waited), "waited {waited} s");
    }
}

#[tokio::test]
async fn ep14_the_node_health_reads_each_state_and_raises_no_alert() {
    let fx = Fx::start(&["service"], &[("exit-code", "7")]).await;
    let mut events = fx.daemon().user().await;
    events.request("events.subscribe", json!({})).await.unwrap();
    fx.until("its first start", |fx| fx.starts() >= 1).await;
    fx.reads("Restarting in 1 s, exited (7)").await;
    let node = fx.node().await.unwrap();
    assert_eq!(node["state"], "restarting");
    std::fs::remove_file(fx.file("exit-code")).unwrap();
    fx.reads("Running").await;
    fx.supervise("extension.stop").await.unwrap();
    fx.reads("Stopped by you").await;
    assert_eq!(fx.node().await.unwrap()["state"], "stopped");
    std::fs::write(fx.file("refuse"), "").unwrap();
    fx.supervise("extension.start").await.unwrap();
    fx.reads("Refused: index.mjs: register failed: no port")
        .await;
    assert_eq!(fx.node().await.unwrap()["state"], "refused");
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(300), events.next_event()).await
    {
        let event = serde_json::to_value(event).unwrap();
        assert!(
            ["rail.changed", "action.userChanged", "mac.loadChanged"]
                .contains(&event["name"].as_str().unwrap()),
            "{event}"
        );
    }
}

#[tokio::test]
async fn ep14_an_extension_without_service_is_not_restarted() {
    let fx = Fx::start(&["panel"], &[]).await;
    fx.until("its first start", |fx| fx.starts() == 1).await;
    fx.kill();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(fx.starts(), 1);
    assert!(
        fx.node()
            .await
            .is_none_or(|node| node["supervision"].is_null())
    );
    let refused = fx.supervise("extension.stop").await.unwrap_err();
    assert_eq!(refused.code, rpc::code::CONFLICT);
}

#[tokio::test]
async fn ep14_restart_stop_and_start_are_forbidden_unattested() {
    let fx = Fx::start(&["service"], &[]).await;
    fx.until("its first start", |fx| fx.starts() == 1).await;
    fx.reads("Running").await;
    for method in ["extension.restart", "extension.stop", "extension.start"] {
        let refused = fx
            .daemon()
            .user()
            .await
            .request(method, json!({ "dir": "svc" }))
            .await
            .unwrap_err();
        assert_eq!(refused.code, rpc::code::FORBIDDEN, "{method}");
    }
    assert_eq!(fx.node().await.unwrap()["supervision"], "Running");
}

#[tokio::test]
async fn ep15_stop_sends_stop_and_kills_a_child_that_ignores_it_after_5_s() {
    let fx = Fx::start(&["service"], &[("ignore-stop", "")]).await;
    fx.until("its first start", |fx| fx.starts() == 1).await;
    fx.reads("Running").await;
    let pid = fx.pid();
    let stopped = Instant::now();
    fx.supervise("extension.stop").await.unwrap();
    let waited = stopped.elapsed().as_secs_f64();
    assert!((5.0..8.0).contains(&waited), "waited {waited} s");
    assert!(!Fx::alive(&pid));
    let heard = std::fs::read_to_string(fx.file("stdin")).unwrap();
    assert!(
        heard.contains(r#""t":"stop""#) && heard.contains(r#""reason":"user""#),
        "{heard}"
    );
}

#[tokio::test]
async fn ep15_after_stop_nothing_restarts_it_also_across_a_rupd_restart_until_start() {
    let mut fx = Fx::start(&["service"], &[]).await;
    fx.until("its first start", |fx| fx.starts() == 1).await;
    fx.reads("Running").await;
    fx.supervise("extension.stop").await.unwrap();
    tokio::time::sleep(Duration::from_millis(2500)).await;
    assert_eq!(fx.starts(), 1);
    fx.restart_daemon();
    fx.reads("Stopped by you").await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(fx.starts(), 1);
    fx.supervise("extension.start").await.unwrap();
    fx.until("its start", |fx| fx.starts() == 2).await;
    fx.reads("Running").await;
    fx.restart_daemon();
    fx.until("its start with the Project", |fx| fx.starts() == 3)
        .await;
}

#[tokio::test]
async fn ep36_a_process_killed_during_a_run_is_named_with_its_signal() {
    let fx = Fx::start(&["service"], &[]).await;
    fx.reads("Running").await;
    let refused = fx
        .daemon()
        .user()
        .await
        .request("action.run", json!({ "name": "svc.killed" }))
        .await
        .unwrap_err();
    assert_eq!(
        refused.message,
        "svc.killed of Extension svc failed: its process was killed (signal 9)"
    );
    fx.reads("Restarting in 1 s, was killed (signal 9)").await;
    let log = fx.base.join("home/.roundup/extension-logs/svc.log");
    assert_eq!(
        std::fs::read_to_string(log).unwrap(),
        "roundup: the process was killed (signal 9)\n"
    );
}

#[tokio::test]
async fn ep36_a_process_killed_at_its_start_is_named_with_its_signal() {
    let fx = Fx::start(&["service"], &[]).await;
    fx.reads("Running").await;
    std::fs::write(fx.file("killed-at-start"), "").unwrap();
    fx.kill();
    fx.reads("Refused: index.mjs: the process was killed (signal 9) before register finished")
        .await;
}
