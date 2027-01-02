use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agents::Agents;
use agents::claude_code::Launcher;
use agents::worktree::Git;
use contracts::agent::RailNode;
use contracts::{Actor, EventData, Status};
use provenance::Touches;
use rpc::{Bus, Ctx, Module, RpcError};
use serde_json::{Value, json};
use terminal::Terminals;

struct StderrLog;

impl log::Log for StderrLog {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        use std::io::Write;
        let line = format!("{} {}", record.level(), record.args());
        let _ = writeln!(std::io::stderr(), "{line}");
        LOGGED.lock().unwrap_or_else(|e| e.into_inner()).push(line);
    }

    fn flush(&self) {}
}

static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn logged() -> Vec<String> {
    LOGGED.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn log_to_stderr() {
    if log::set_logger(&StderrLog).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
}

pub const PATIENCE: Duration = Duration::from_secs(10);

const ACK_WAIT: Duration = Duration::from_secs(2);

pub struct Fixture {
    pub dir: tempfile::TempDir,
    pub bus: Bus,
    pub events: rpc::Live,
    pub agents: Agents,
    pub terminals: Arc<Terminals>,
}

const INBOX_LOG: &str = "inbox.log";
pub const WITHDRAWN: &str = "withdrawn.txt";

pub fn fake_claude(dir: &Path, body: &str) -> String {
    let path = dir.join("fake-claude");
    std::fs::write(&path, format!("#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nif [ \"$1\" = --version ]; then echo '2.1.300 (Claude Code)'; exit 0; fi\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path.to_string_lossy().into_owned()
}

pub fn open_in(dir: &Path, bus: &Bus, bin: &str) -> (Agents, Arc<Terminals>) {
    open_in_with_git(dir, bus, bin, Git::from_env())
}

pub fn open_in_with_git(dir: &Path, bus: &Bus, bin: &str, git: Git) -> (Agents, Arc<Terminals>) {
    open_wired(dir, bus, bin, git, agents::Quiet::default())
}

pub fn open_wired(
    dir: &Path,
    bus: &Bus,
    bin: &str,
    git: Git,
    wiring: agents::Quiet,
) -> (Agents, Arc<Terminals>) {
    let terminals = Arc::new(Terminals::open(dir, bus.clone()).unwrap());
    open_over(dir, bus, bin, git, wiring, terminals)
}

fn open_over(
    dir: &Path,
    bus: &Bus,
    bin: &str,
    git: Git,
    wiring: agents::Quiet,
    terminals: Arc<Terminals>,
) -> (Agents, Arc<Terminals>) {
    let log = dir.join(INBOX_LOG);
    let withdrawn = dir.join(WITHDRAWN);
    let wiring = wiring.with_withdrawn(move |id| std::fs::write(&withdrawn, id).unwrap());
    let wiring = wiring.with_inbox(move |id, text| {
        use std::io::Write;
        let line = json!({"to": id, "body": text}).to_string();
        let mut file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&log)
            .unwrap();
        writeln!(file, "{line}").unwrap();
    });
    open_unwired(dir, bus, bin, git, wiring, terminals)
}

pub fn open_unwired(
    dir: &Path,
    bus: &Bus,
    bin: &str,
    git: Git,
    wiring: agents::Quiet,
    terminals: Arc<Terminals>,
) -> (Agents, Arc<Terminals>) {
    let rup = dir.join("rup");
    std::fs::write(&rup, "").unwrap();
    let launcher = Launcher::new(bin, dir.join("claude.json"), rup, None);
    let agents = Agents::open_with(
        dir,
        bus.clone(),
        Arc::clone(&terminals),
        launcher,
        git,
        wiring.shared(),
    )
    .unwrap()
    .with_channel_wait(false);
    (agents, terminals)
}

pub fn init_repo(path: &Path) {
    let git = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .current_dir(path)
            .args(args)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "git {args:?} failed in {}",
            path.display()
        );
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["config", "user.email", "roundup@example.com"]);
    git(&["config", "user.name", "roundup"]);
    std::fs::write(path.join("README.md"), "hi\n").unwrap();
    git(&["add", "README.md"]);
    git(&["commit", "-q", "-m", "init"]);
}

impl Fixture {
    pub fn new() -> Self {
        Self::running(":")
    }

    pub fn acking_soon(mut self) -> Self {
        self.agents = self.agents.with_resume_ack_bound(ACK_WAIT);
        self
    }

    pub fn running(script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_claude(dir.path(), script);
        Self::over(dir, Bus::new(), &bin)
    }

    pub fn running_without_inbox(script: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_claude(dir.path(), script);
        let bus = Bus::new();
        let events = bus.subscribe();
        let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
        let (agents, terminals) = open_unwired(
            dir.path(),
            &bus,
            &bin,
            Git::from_env(),
            agents::Quiet::default(),
            terminals,
        );
        Self {
            dir,
            bus,
            events,
            agents,
            terminals,
        }
    }

    pub fn running_wired(script: &str, wiring: agents::Quiet) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_claude(dir.path(), script);
        let bus = Bus::new();
        let events = bus.subscribe();
        let (agents, terminals) = open_wired(dir.path(), &bus, &bin, Git::from_env(), wiring);
        Self {
            dir,
            bus,
            events,
            agents,
            terminals,
        }
    }

    pub fn running_switched(
        script: &str,
        renaming: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = fake_claude(dir.path(), script);
        let bus = Bus::new();
        let events = bus.subscribe();
        let wiring = agents::Quiet::default().with_renaming(renaming);
        let (agents, terminals) = open_wired(dir.path(), &bus, &bin, Git::from_env(), wiring);
        Self {
            dir,
            bus,
            events,
            agents,
            terminals,
        }
    }

    pub fn in_git_project(script: &str, git: Git) -> Self {
        let project = tempfile::tempdir().unwrap();
        init_repo(project.path());
        let roundup = project.path().join(".roundup");
        std::fs::create_dir_all(&roundup).unwrap();
        std::fs::write(roundup.join("spare.json"), r#"{"count": 0}"#).unwrap();
        let bin = fake_claude(project.path(), script);
        let bus = Bus::new();
        let events = bus.subscribe();
        let (agents, terminals) = open_in_with_git(&roundup, &bus, &bin, git);
        Self {
            dir: project,
            bus,
            events,
            agents,
            terminals,
        }
    }

    pub fn over(dir: tempfile::TempDir, bus: Bus, bin: &str) -> Self {
        let events = bus.subscribe();
        let (agents, terminals) = open_in(dir.path(), &bus, bin);
        Self {
            dir,
            bus,
            events,
            agents,
            terminals,
        }
    }

    pub fn reopen(self) -> Self {
        let Self {
            dir, bus, agents, ..
        } = self;
        drop(agents);
        let bin = dir
            .path()
            .join("fake-claude")
            .to_string_lossy()
            .into_owned();
        if dir.path().join(".roundup").is_dir() {
            let events = bus.subscribe();
            let (agents, terminals) = open_in(&dir.path().join(".roundup"), &bus, &bin);
            Self {
                dir,
                bus,
                events,
                agents,
                terminals,
            }
        } else {
            Self::over(dir, bus, &bin)
        }
    }

    pub fn reopen_over_core(self) -> Self {
        let Self {
            dir,
            bus,
            agents,
            terminals,
            ..
        } = self;
        drop(agents);
        let bin = dir
            .path()
            .join("fake-claude")
            .to_string_lossy()
            .into_owned();
        let events = bus.subscribe();
        let (agents, terminals) = open_over(
            dir.path(),
            &bus,
            &bin,
            Git::from_env(),
            agents::Quiet::default(),
            terminals,
        );
        Self {
            dir,
            bus,
            events,
            agents,
            terminals,
        }
    }

    pub fn reopen_without_core(self) -> Self {
        let Self {
            dir, bus, agents, ..
        } = self;
        drop(agents);
        let bin = dir
            .path()
            .join("fake-claude")
            .to_string_lossy()
            .into_owned();
        let terminals = Arc::new(
            Terminals::open(dir.path(), bus.clone())
                .unwrap()
                .with_core("herdr-core-absent-hm7589a"),
        );
        let events = bus.subscribe();
        let (agents, terminals) = open_over(
            dir.path(),
            &bus,
            &bin,
            Git::from_env(),
            agents::Quiet::default(),
            terminals,
        );
        Self {
            dir,
            bus,
            events,
            agents,
            terminals,
        }
    }

    pub fn inbox(&self) -> Vec<(String, String)> {
        let root = if self.dir.path().join(".roundup").is_dir() {
            self.dir.path().join(".roundup")
        } else {
            self.dir.path().to_owned()
        };
        let Ok(log) = std::fs::read_to_string(root.join(INBOX_LOG)) else {
            return Vec::new();
        };
        log.lines()
            .map(|line| {
                let line: Value = serde_json::from_str(line).unwrap();
                (
                    line["to"].as_str().unwrap().to_owned(),
                    line["body"].as_str().unwrap().to_owned(),
                )
            })
            .collect()
    }

    pub async fn until_inbox(&self, count: usize) -> Vec<(String, String)> {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let inbox = self.inbox();
                if inbox.len() >= count {
                    return inbox;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("coordination reaches the inbox")
    }

    pub async fn call(&self, method: &str, params: Value) -> Result<Value, RpcError> {
        if method == "agent.signal"
            && let Some(conversation) = params["payload"]["session_id"].as_str()
            && params["payload"]["hook_event_name"] == "SessionStart"
        {
            self.save_transcript(conversation);
        }
        self.agents.call(&self.ctx(), method, params).await
    }

    fn save_transcript(&self, conversation: &str) {
        let config = self.dir.path().join(".roundup");
        let cwd = self.dir.path().canonicalize().unwrap();
        let folder: String = cwd
            .to_string_lossy()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        save_transcript_in(
            if config.is_dir() {
                &config
            } else {
                self.dir.path()
            },
            &folder,
            conversation,
        );
    }

    pub fn ctx(&self) -> Ctx {
        Ctx {
            actor: Actor::user(),
            bus: self.bus.clone(),
            touches: Arc::new(Touches::in_memory().unwrap()),
        }
    }

    pub async fn spawn(
        &self,
        parent: Option<&str>,
        prompt: Option<&str>,
    ) -> Result<RailNode, RpcError> {
        let cwd = self.dir.path().to_string_lossy().into_owned();
        let params = json!({"cwd": cwd, "prompt": prompt, "parent": parent});
        let node = self.call("agent.spawn", params).await?;
        Ok(serde_json::from_value(node).unwrap())
    }

    pub async fn spawn_as(&self, caller: &str, parent: Option<&str>) -> Result<RailNode, RpcError> {
        let cwd = self.dir.path().to_string_lossy().into_owned();
        let mut ctx = self.ctx();
        ctx.actor = Actor {
            kind: contracts::ActorKind::Agent,
            id: caller.to_owned(),
            parent: None,
        };
        let params = json!({"cwd": cwd, "parent": parent, "role": "job"});
        let node = self.agents.call(&ctx, "agent.spawn", params).await?;
        Ok(serde_json::from_value(node).unwrap())
    }

    pub async fn spawn_as_agent(&self, caller: &str) -> String {
        self.spawn_as(caller, None).await.unwrap().base.id
    }

    pub async fn workstream(&self, name: &str, parent: Option<&str>) -> String {
        let node = self
            .call(
                "rail.createWorkstream",
                json!({"name": name, "parent": parent}),
            )
            .await
            .unwrap();
        node["id"].as_str().unwrap().to_owned()
    }

    pub async fn attempt(&self, id: &str) -> String {
        self.tree()
            .await
            .into_iter()
            .find(|n| n.id == id)
            .and_then(|n| n.attempt().map(String::from))
            .unwrap_or_else(|| "1".into())
    }

    pub async fn core_turn(&self, id: &str) {
        self.call("agent.spawnPrompt", serde_json::json!({ "id": id }))
            .await
            .unwrap();
    }

    pub async fn tree(&self) -> Vec<RailNode> {
        let tree = self.call("rail.tree", Value::Null).await.unwrap();
        serde_json::from_value(tree).unwrap()
    }

    pub fn changed(&mut self) -> usize {
        std::iter::from_fn(|| self.events.try_recv().ok())
            .filter(|event| matches!(event.data, EventData::RailChanged))
            .count()
    }

    pub async fn until(&self, done: impl Fn(&[RailNode]) -> bool) -> Vec<RailNode> {
        tokio::time::timeout(PATIENCE, async {
            loop {
                let tree = self.tree().await;
                if done(&tree) {
                    return tree;
                }
                agents::lane::unlaned()
                    .joined(|| std::thread::park_timeout(Duration::from_millis(20)))
                    .await
                    .unwrap();
            }
        })
        .await
        .expect("the tree reaches the expected state in time")
    }
}

pub fn save_transcript_in(config: &Path, folder: &str, conversation: &str) {
    let projects = config.join("projects");
    let name = format!("{conversation}.jsonl");
    let saved = std::fs::read_dir(&projects).is_ok_and(|folders| {
        folders
            .flatten()
            .any(|folder| folder.path().join(&name).exists())
    });
    if !saved {
        let folder = projects.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(name), "{}\n").unwrap();
    }
}

pub async fn until_file(path: &Path) -> String {
    until_holds(&format!("{} is written", path.display()), || {
        std::fs::read_to_string(path).is_ok_and(|text| !text.is_empty())
    })
    .await;
    std::fs::read_to_string(path).unwrap()
}

pub async fn until_holds(what: &str, holds: impl Fn() -> bool) {
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    for _ in 0..500 {
        if holds() {
            return;
        }
        tick.tick().await;
    }
    panic!("never held: {what}");
}

pub fn status_of<'a>(tree: &'a [RailNode], id: &str) -> &'a Status {
    tree.iter()
        .find(|node| node.id == id)
        .and_then(|node| node.status())
        .expect("an Agent has a Status")
}

pub fn hold_starts(f: &Fixture) -> std::path::PathBuf {
    let config = f.dir.path().join("claude.json");
    let _ = std::fs::remove_file(&config);
    let made = std::process::Command::new("mkfifo")
        .arg(&config)
        .status()
        .unwrap();
    assert!(made.success());
    config
}

pub async fn release(config: std::path::PathBuf) {
    agents::lane::unlaned()
        .joined(move || std::fs::write(config, "{}"))
        .await
        .unwrap()
        .unwrap();
}

pub const GATED: &str = "stty raw -echo; D=\"$(dirname \"$0\")\"; echo 1 > \"$D/ready\"; \
    exec 3<&0; cat <&3 > \"$D/dropped\" & P=$!; until [ -e \"$D/star\" ]; do sleep 0.02; done; \
    kill $P; wait $P; printf '\\033]0;\\342\\234\\263 Claude Code\\007'; exec cat > \"$D/typed\"";

pub fn star(dir: &Path) {
    std::fs::write(dir.join("star"), "1").unwrap();
}

pub fn renames(events: &mut rpc::Live) -> Vec<(String, String)> {
    let mut changes = Vec::new();
    loop {
        match events.try_recv() {
            Ok(event) => {
                let event = serde_json::to_value(event).unwrap();
                if event["name"] == "rail.renamed" {
                    changes.push((
                        event["data"]["id"].as_str().unwrap().into(),
                        event["data"]["name"].as_str().unwrap().into(),
                    ));
                }
            }
            Err(tokio::sync::broadcast::error::TryRecvError::Empty) => return changes,
            Err(error) => panic!("rename consumer failed: {error}"),
        }
    }
}
