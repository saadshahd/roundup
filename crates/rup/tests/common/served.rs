use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const SERVE_ENV: &str = "ROUNDUP_TEST_SERVE_DIR";

#[tokio::test]
async fn serve_for_the_parent() {
    let Some(dir) = std::env::var_os(SERVE_ENV) else {
        return;
    };
    let dir = Path::new(&dir);
    let (daemon, watchers) = rupd::Daemon::open(&dir.join(".roundup")).unwrap();
    daemon.reattach_owners().await.unwrap();
    let listener = tokio::net::UnixListener::bind(dir.join("rupd.sock")).unwrap();
    tokio::spawn(rupd::drain::run(dir.join("rupq"), dir.join("rupd.sock")));
    rupd::serve(listener, std::sync::Arc::new(daemon), watchers)
        .await
        .unwrap();
}

#[allow(dead_code)]
pub fn serve(dir: &Path, socket: &Path) -> tokio::task::JoinHandle<std::io::Result<()>> {
    let (daemon, watchers) = rupd::Daemon::open(&dir.join(".roundup")).unwrap();
    let daemon = Arc::new(daemon);
    tokio::spawn(rupd::serve(
        tokio::net::UnixListener::bind(socket).unwrap(),
        daemon,
        watchers,
    ))
}

pub struct Served {
    pub dir: tempfile::TempDir,
    child: Child,
    stderr: Arc<Mutex<Vec<u8>>>,
}

impl Served {
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub async fn start(fake_claude: &str, extra_env: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("fake-claude");
        let fake_claude = fake_claude.replacen(
            "#!/bin/sh\n",
            "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nif [ \"$1\" = --version ]; then echo '2.1.300 (Claude Code)'; exit 0; fi\n",
            1,
        );
        std::fs::write(&fake, fake_claude).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "common::serve_for_the_parent", "--nocapture"])
            .env(SERVE_ENV, dir.path())
            .env("RUPD_SOCKET", dir.path().join("rupd.sock"))
            .env("ROUNDUP_CLAUDE_BIN", &fake)
            .env("ROUNDUP_RUP_BIN", env!("CARGO_BIN_EXE_rup"))
            .env("RUPQ_DIR", dir.path().join("rupq"))
            .env("CLAUDE_CONFIG_DIR", dir.path())
            .envs(extra_env.iter().copied())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stderr = Arc::new(Mutex::new(Vec::new()));
        let (mut pipe, kept) = (child.stderr.take().unwrap(), Arc::clone(&stderr));
        std::thread::spawn(move || {
            let mut chunk = [0; 4096];
            while let Ok(n @ 1..) = pipe.read(&mut chunk) {
                let _ = std::io::stderr().write_all(&chunk[..n]);
                kept.lock().unwrap().extend_from_slice(&chunk[..n]);
            }
        });
        let served = Self { dir, child, stderr };
        served.wait_ready().await;
        served
    }

    #[allow(dead_code)]
    pub async fn restart(&mut self, extra_env: &[(&str, &str)]) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
        std::fs::remove_file(self.socket()).unwrap();
        self.child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "common::serve_for_the_parent", "--nocapture"])
            .env(SERVE_ENV, self.dir.path())
            .env("RUPD_SOCKET", self.socket())
            .env("ROUNDUP_CLAUDE_BIN", self.dir.path().join("fake-claude"))
            .env("ROUNDUP_RUP_BIN", env!("CARGO_BIN_EXE_rup"))
            .env("CLAUDE_CONFIG_DIR", self.dir.path())
            .envs(extra_env.iter().copied())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        self.wait_ready().await;
    }

    async fn wait_ready(&self) {
        for _ in 0..500 {
            if rpc::Client::connect(&self.socket()).await.is_ok() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("the Daemon never listened");
    }

    pub fn socket(&self) -> std::path::PathBuf {
        self.dir.path().join("rupd.sock")
    }

    #[allow(dead_code)]
    pub fn stderr(&self) -> String {
        String::from_utf8_lossy(&self.stderr.lock().unwrap()).into_owned()
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[allow(dead_code)]
pub struct NamedRail {
    pub served: Served,
    pub user: rpc::Client,
    pub door: String,
    pub child: String,
    pub peer: String,
}

#[allow(dead_code)]
impl NamedRail {
    pub async fn start() -> Self {
        Self::start_with(&[]).await
    }

    pub async fn start_with(extra_env: &[(&str, &str)]) -> Self {
        use serde_json::json;
        let fake = format!(
            "#!/bin/sh\nexec python3 '{}/tests/e2e/fake_claude.py' \"$@\"\n",
            env!("CARGO_MANIFEST_DIR")
        );
        let env = [&[("FAKE_CLAUDE_PROMPT_LOG", "/dev/null")], extra_env].concat();
        let served = Served::start(&fake, &env).await;
        for args in [
            vec!["init", "-b", "main"],
            vec![
                "-c",
                "user.name=Test",
                "-c",
                "user.email=test@example.com",
                "commit",
                "--allow-empty",
                "-m",
                "initial",
            ],
        ] {
            let output = Command::new("git")
                .args(args)
                .current_dir(served.dir.path())
                .output()
                .unwrap();
            assert!(output.status.success(), "{:?}", output);
        }
        let user = rpc::Client::connect(&served.socket()).await.unwrap();
        user.request("project.setWorktrees", json!({"on":true,"check":null}))
            .await
            .unwrap();
        let door = user
            .request("rail.createWorkstream", json!({"name":"Research"}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut events = rpc::Client::connect(&served.socket()).await.unwrap();
        events.request("events.subscribe", ()).await.unwrap();
        user.request("rail.startDoor", json!({"id":door}))
            .await
            .unwrap();
        Self::idle(&mut events, &door).await;
        let mut fx = Self {
            served,
            user,
            door,
            child: String::new(),
            peer: String::new(),
        };
        fx.child = fx.spawn("Writer").await;
        fx.peer = fx.spawn("Reviewer").await;
        fx
    }

    pub async fn idle(events: &mut rpc::Client, id: &str) {
        tokio::time::timeout(Duration::from_secs(20), async {
            while let Some(event) = events.next_event().await {
                if let contracts::EventData::AgentStatus(status) = event.data
                    && status.id == id
                    && status.status.kind == contracts::Kind::Idle
                {
                    return;
                }
            }
            panic!("event connection closed");
        })
        .await
        .expect("Agent became idle");
    }

    pub async fn spawn(&self, name: &str) -> String {
        use serde_json::json;
        let mut events = rpc::Client::connect(&self.served.socket()).await.unwrap();
        events.request("events.subscribe", ()).await.unwrap();
        let id = self
            .user
            .request(
                "agent.spawn",
                json!({"cwd":self.served.dir.path(),"parent":self.door,"name":name}),
            )
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        Self::idle(&mut events, &id).await;
        self.saved(&id).await;
        id
    }

    async fn saved(&self, id: &str) {
        let mut ticks = tokio::time::interval(Duration::from_millis(20));
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                ticks.tick().await;
                let tree = self.user.request("rail.tree", ()).await.unwrap();
                let node = tree
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|node| node["id"] == id);
                if node.is_some_and(|node| node["has_conversation"] == true) {
                    return;
                }
            }
        })
        .await
        .expect("the Daemon saved the Agent's conversation");
    }

    pub async fn rename(&self) {
        for (id, name) in [
            (&self.door, "Planning"),
            (&self.child, "Author"),
            (&self.peer, "Editor"),
        ] {
            self.user
                .request("rail.rename", serde_json::json!({"id":id,"name":name}))
                .await
                .unwrap();
        }
    }
}

#[allow(dead_code)]
pub struct QuotaProject {
    pub dir: tempfile::TempDir,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
}

#[allow(dead_code)]
impl QuotaProject {
    pub async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(".roundup")).unwrap();
        std::fs::write(dir.path().join(".roundup/test-publication-quota"), "64").unwrap();
        let server = serve(dir.path(), &dir.path().join("rupd.sock"));
        Self { dir, server }
    }

    pub fn data_dir(&self) -> std::path::PathBuf {
        self.dir.path().join(".roundup")
    }

    pub async fn client(&self) -> rpc::Client {
        rpc::Client::connect(&self.dir.path().join("rupd.sock"))
            .await
            .unwrap()
    }

    pub async fn restart(&mut self) {
        self.server.abort();
        assert!((&mut self.server).await.unwrap_err().is_cancelled());
        std::fs::remove_file(self.dir.path().join("rupd.sock")).unwrap();
        self.server = serve(self.dir.path(), &self.dir.path().join("rupd.sock"));
    }
}

impl Drop for QuotaProject {
    fn drop(&mut self) {
        self.server.abort();
    }
}
