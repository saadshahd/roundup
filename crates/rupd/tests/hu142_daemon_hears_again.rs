use crate::attested::{Attested, fake_claude};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MODULE: &str = r#"import { appendFileSync } from "node:fs";
const log = (line) => appendFileSync(new URL("log.jsonl", import.meta.url), JSON.stringify(line) + "\n");
export function register(on) {
  on("todo", async ($, frame) => {
    log({ todo: frame.event });
    if (frame.event !== "owned") return;
    try {
      const { project } = await $.daemon.ping();
      const { id } = await $.agents.spawn({ cwd: project, prompt: "p", name: "step", visibility: "shown", todo: frame.id });
      log({ spawned: id });
    } catch (error) { log({ error: error.message }); }
  });
  on("agent", async (_$, frame) => log({ agent: frame.agent, event: frame.event }));
}
"#;

struct Fx {
    daemon: Attested,
    base: PathBuf,
    log: PathBuf,
    _root: tempfile::TempDir,
}

fn spawn(base: &Path) -> Attested {
    Attested::start(base, "proj", |command| fake_claude(command, base))
}

impl Fx {
    async fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let dir = base.join("home/.roundup/extensions/echo");
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = json!({
            "name": "echo",
            "module": "index.mjs",
            "permissions": ["agents", "todos"],
            "uses": ["service", "todos.own", "agents.place"],
        });
        std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.join("index.mjs"), MODULE).unwrap();
        let daemon = spawn(&base);
        daemon.set_on("echo", true).await;
        Self {
            daemon,
            base,
            log: dir.join("log.jsonl"),
            _root: root,
        }
    }

    fn restart(&mut self) {
        self.daemon.kill();
        self.daemon = spawn(&self.base);
    }

    fn kill_stand_ins(&self) {
        let base = self.base.to_string_lossy().into_owned();
        for entry in std::fs::read_dir("/proc").unwrap().flatten() {
            let Ok(cmdline) = std::fs::read(entry.path().join("cmdline")) else {
                continue;
            };
            let cmdline = String::from_utf8_lossy(&cmdline).replace('\0', " ");
            if cmdline.contains("fake_claude.py") && cmdline.contains(&base) {
                let _ = std::process::Command::new("kill")
                    .arg(entry.file_name())
                    .status();
            }
        }
    }

    fn lines(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    async fn until(&self, what: &str, ready: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        for _ in 0..300 {
            let lines = self.lines();
            if ready(&lines) {
                return lines;
            }
            tick.tick().await;
        }
        panic!("{what}: {:?}", self.lines());
    }

    async fn give_a_todo(&self) -> (u64, String) {
        let app = self.daemon.app().await;
        let todo = app
            .request("todo.create", json!({"title": "Mend", "body": ""}))
            .await
            .unwrap();
        let id = todo["id"].as_u64().unwrap();
        app.request(
            "todo.assign",
            json!({"id": id, "owner": {"kind": "ext", "id": "ext:echo", "parent": null}}),
        )
        .await
        .unwrap();
        let lines = self
            .until("no step Agent", |lines| {
                lines.iter().any(|l| l["spawned"].is_string())
            })
            .await;
        let agent = lines.iter().find_map(|l| l["spawned"].as_str()).unwrap();
        (id, agent.to_owned())
    }

    async fn kind_of(&self, agent: &str) -> Option<String> {
        let tree = self.daemon.tree().await;
        let node = tree.iter().find(|node| node["id"] == agent)?;
        node["status"]["kind"]
            .as_str()
            .or_else(|| node["door"]["status"]["kind"].as_str())
            .map(str::to_owned)
    }
}

fn told(lines: &[Value], agent: &str, event: &str) -> usize {
    lines
        .iter()
        .filter(|l| l["agent"] == agent && l["event"] == event)
        .count()
}

#[tokio::test]
async fn hu142_a_running_agent_is_heard_again_after_a_daemon_restart() {
    let mut fx = Fx::start().await;
    let (_, agent) = fx.give_a_todo().await;
    fx.restart();
    let app = fx.daemon.app().await;
    app.request("agent.stop", json!({"id": agent}))
        .await
        .unwrap();
    let lines = fx
        .until("no ended frame after the restart", |lines| {
            told(lines, &agent, "ended") > 0
        })
        .await;
    assert_eq!(told(&lines, &agent, "ended"), 1, "{lines:?}");
}

#[tokio::test]
async fn hu142_an_agent_that_ended_while_the_daemon_was_down_is_heard_once() {
    let mut fx = Fx::start().await;
    let (_, agent) = fx.give_a_todo().await;
    fx.daemon.kill();
    fx.kill_stand_ins();
    tokio::time::sleep(Duration::from_secs(1)).await;
    fx.restart();
    fx.until("no ended frame", |lines| told(lines, &agent, "ended") > 0)
        .await;
    fx.restart();
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(told(&fx.lines(), &agent, "ended"), 1, "{:?}", fx.lines());
}

#[tokio::test]
async fn hu142_taking_a_todo_back_still_stops_its_agent_after_a_restart() {
    let mut fx = Fx::start().await;
    let (todo, agent) = fx.give_a_todo().await;
    fx.restart();
    let app = fx.daemon.app().await;
    app.request(
        "todo.assign",
        json!({"id": todo, "owner": serde_json::to_value(contracts::Actor::user()).unwrap()}),
    )
    .await
    .unwrap();
    let lines = fx
        .until("the Agent was not stopped", |lines| {
            told(lines, &agent, "ended") > 0
        })
        .await;
    assert_eq!(
        told(&lines, &agent, "ended"),
        1,
        "{lines:?} {:?}",
        fx.kind_of(&agent).await
    );
}
