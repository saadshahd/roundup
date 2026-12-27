use crate::rupd_harness;
use backon::{ConstantBuilder, Retryable};
use rpc::Client;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const CALLER: &str = r#"
import json, socket, sys
sock = socket.socket(socket.AF_UNIX)
sock.connect(sys.argv[1])
lines = sock.makefile("rw")
def call(id, method, params):
    lines.write(json.dumps({"jsonrpc": "2.0", "id": id, "method": method, "params": params}) + "\n")
    lines.flush()
    while True:
        reply = json.loads(lines.readline())
        if reply.get("id") == id:
            return reply
if len(sys.argv) > 6:
    import os, time
    while not os.path.exists(sys.argv[6]):
        time.sleep(0.02)
if sys.argv[2]:
    call(1, "daemon.identify", {"actor": json.loads(sys.argv[2])})
open(sys.argv[5], "w").write(json.dumps(call(2, sys.argv[3], json.loads(sys.argv[4]))))
"#;

struct Run {
    _daemon: rupd_harness::Rupd,
    dir: PathBuf,
    _root: tempfile::TempDir,
    user: Client,
}

struct Child<'a> {
    out: &'a Path,
    method: &'a str,
    params: Option<fn(&Path) -> Value>,
    detach: Option<Detach<'a>>,
}

pub(crate) enum Marks {
    Own,
    Named(&'static str),
    Removed,
    Parent,
}

struct Detach<'a> {
    marks: Marks,
    wait_for: &'a Path,
}

fn rupd(dir: &Path, data: &Path, root: &Path, child: Option<Child<'_>>) -> rupd_harness::Rupd {
    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    rupd_harness::start(&bin, dir, true, |cmd| {
        cmd.env("ROUNDUP_RUP_BIN", bin.with_file_name("rup"))
            .env(
                "ROUNDUP_CLAUDE_BIN",
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py"),
            )
            .env("ROUNDUP_SIDECAR_DIR", root.join("unused-sidecar"))
            .env("CLAUDE_CONFIG_DIR", root.join("config"))
            .env("ROUNDUP_DATA_DIR", data)
            .env("FAKE_CLAUDE_LAUNCH_LOG", root.join("launches"));
        if let Some(Child {
            out,
            method,
            params,
            detach,
        }) = child
        {
            let socket = dir.join("rupd.sock");
            let params = params.map_or_else(
                || json!({"cwd": dir, "role": "job", "prompt": "p", "settings": {"env": {"A": "1"}}}),
                |params| params(dir),
            );
            let mut argv = vec![
                "python3".to_owned(),
                root.join("caller.py").display().to_string(),
                socket.display().to_string(),
                String::new(),
                method.to_owned(),
                params.to_string(),
                out.display().to_string(),
            ];
            if let Some(Detach { marks, wait_for }) = detach {
                argv.push(wait_for.display().to_string());
                let env = match marks {
                    Marks::Own => vec![],
                    Marks::Named(id) => vec!["env".to_owned(), format!("ROUNDUP_AGENT={id}")],
                    Marks::Removed => ["env", "-u", "ROUNDUP_AGENT", "-u", "ROUNDUP_PROJECT_DATA"]
                        .map(str::to_owned)
                        .to_vec(),
                    Marks::Parent => ["sh", "-c", "\"$@\" & wait", "sh"]
                        .into_iter()
                        .chain(["env", "-u", "ROUNDUP_AGENT", "-u", "ROUNDUP_PROJECT_DATA"])
                        .map(str::to_owned)
                        .collect(),
                };
                argv.splice(0..0, env);
                let mut wrapped = ["sh", "-c", "( \"$@\" & ) &", "sh"]
                    .map(str::to_owned)
                    .to_vec();
                wrapped.extend(argv);
                argv = wrapped;
            }
            cmd.env("FAKE_CLAUDE_CHILD_PROCESS", json!(argv).to_string());
        }
    })
}

impl Run {
    async fn start(agent_out: Option<&Path>) -> Self {
        let child = agent_out.map(|out| Child {
            out,
            method: "agent.spawn",
            params: None,
            detach: None,
        });
        Self::start_with(child).await
    }

    async fn start_with(child: Option<Child<'_>>) -> Self {
        Self::start_in(child, false).await
    }

    async fn start_in(child: Option<Child<'_>>, linked: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let real = root.path().canonicalize().unwrap();
        let dir = if linked {
            let link = real.join("link");
            std::os::unix::fs::symlink(&real, &link).unwrap();
            link.join("proj")
        } else {
            real.join("proj")
        };
        std::fs::create_dir_all(dir.join("work")).unwrap();
        std::fs::write(root.path().join("caller.py"), CALLER).unwrap();
        let data = root.path().canonicalize().unwrap().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let daemon = rupd(&dir, &data, root.path(), child);
        let user = Client::connect(&daemon.socket).await.unwrap();
        Self {
            _daemon: daemon,
            dir,
            _root: root,
            user,
        }
    }

    fn spawn_params(&self, settings: Option<Value>) -> Value {
        let mut params = json!({"cwd": self.dir});
        if let Some(settings) = settings {
            params["settings"] = settings;
        }
        params
    }

    async fn saved_conversation(&self, id: &Value) {
        let read = || async {
            let tree = self.user.request("rail.tree", Value::Null).await.unwrap();
            let saved = tree
                .as_array()
                .unwrap()
                .iter()
                .any(|n| n["id"] == *id && n["has_conversation"] == json!(true));
            if saved { Ok(()) } else { Err("not yet") }
        };
        read.retry(patient()).await.expect("the saved conversation");
    }

    async fn agents(&self) -> usize {
        let tree = self.user.request("rail.tree", Value::Null).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .filter(|n| n["kind"] == "agent")
            .count()
    }
}

fn patient() -> ConstantBuilder {
    ConstantBuilder::default()
        .with_delay(Duration::from_millis(25))
        .with_max_times(600)
}

async fn reply_at(out: &Path) -> Value {
    let read = || async {
        let text = std::fs::read_to_string(out).map_err(|e| e.to_string())?;
        serde_json::from_str::<Value>(&text).map_err(|e| e.to_string())
    };
    read.retry(patient())
        .await
        .expect("the caller wrote its reply")
}

const FORBIDDEN: i64 = rpc::code::FORBIDDEN;

#[tokio::test]
async fn st4_an_agent_with_settings_is_forbidden_and_starts_nothing() {
    let out = tempfile::tempdir().unwrap();
    let out = out.path().join("agent.json");
    let run = Run::start(Some(&out)).await;
    run.user
        .request("agent.spawn", run.spawn_params(None))
        .await
        .unwrap();
    let reply = reply_at(&out).await;
    assert_eq!(reply["error"]["code"], FORBIDDEN, "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("settings")
    );
    assert_eq!(run.agents().await, 1, "only the user's Agent");
}

#[tokio::test]
async fn st4_a_spawn_without_settings_is_decided_as_before() {
    let run = Run::start(None).await;
    run.user
        .request("agent.spawn", run.spawn_params(None))
        .await
        .unwrap();
    run.user
        .request(
            "agent.spawn",
            run.spawn_params(Some(json!({"env": {"A": "1"}}))),
        )
        .await
        .unwrap();
    assert_eq!(run.agents().await, 2);
}

impl Run {
    fn spawn_with_dirs(&self, dirs: &[&str]) -> Value {
        json!({"cwd": self.dir, "extraDirs": dirs})
    }

    async fn added_dirs(&self, launches: usize) -> Vec<Vec<String>> {
        let log = self._root.path().join("launches");
        let read = || async {
            let text = std::fs::read_to_string(&log).map_err(|e| e.to_string())?;
            let all: Vec<Value> = text
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            if all.len() < launches {
                return Err("not yet".to_owned());
            }
            Ok(all
                .iter()
                .map(|launch| {
                    let argv: Vec<&str> = launch["argv"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .filter_map(Value::as_str)
                        .collect();
                    argv.windows(2)
                        .filter(|pair| pair[0] == "--add-dir")
                        .map(|pair| pair[1].to_owned())
                        .collect()
                })
                .collect())
        };
        read.retry(patient()).await.expect("the launch log")
    }
}

#[tokio::test]
async fn sd1_an_agent_spawn_with_extra_dirs_inside_the_bounds_starts_the_child() {
    let run = Run::start(None).await;
    let inside = std::env::temp_dir().join("sd1-assets");
    let inside = inside.to_str().unwrap();
    run.user
        .request("agent.spawn", run.spawn_with_dirs(&[inside]))
        .await
        .unwrap();
    assert_eq!(run.added_dirs(1).await, [[inside.to_owned()]]);
}

#[tokio::test]
async fn sd1_a_path_outside_the_bounds_or_with_dotdot_is_invalid_and_starts_nothing() {
    let run = Run::start(None).await;
    let tmp = std::env::temp_dir();
    let dotdot = format!("{}/x/../y", tmp.display());
    for bad in ["/etc", "relative/dir", dotdot.as_str()] {
        let err = run
            .user
            .request("agent.spawn", run.spawn_with_dirs(&[bad]))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(bad), "{err}");
    }
    assert_eq!(run.agents().await, 0);
}

#[tokio::test]
async fn sd1_extra_dirs_survive_a_resume() {
    let run = Run::start(None).await;
    let inside = std::env::temp_dir().join("sd1-resume");
    let inside = inside.to_str().unwrap();
    let node = run
        .user
        .request("agent.spawn", run.spawn_with_dirs(&[inside]))
        .await
        .unwrap();
    run.added_dirs(1).await;
    run.saved_conversation(&node["id"]).await;
    run.user
        .request("agent.stop", json!({"id": node["id"]}))
        .await
        .unwrap();
    run.user
        .request("agent.resume", json!({"id": node["id"]}))
        .await
        .expect("the resume");
    let launches = run.added_dirs(2).await;
    assert_eq!(launches[1], [inside.to_owned()]);
}

#[tokio::test]
async fn sd5_the_spool_line_is_applied_when_the_temporary_directory_is_spelled_through_a_symlink() {
    let run = Run::start_in(None, true).await;
    let node = run
        .user
        .request("agent.spawn", run.spawn_with_dirs(&[]))
        .await
        .unwrap();
    run.saved_conversation(&node["id"]).await;
}

async fn detached_spawn_with_settings(marks: Marks) -> (Value, usize) {
    detached_call(
        marks,
        "agent.spawn",
        |dir| json!({"cwd": dir, "settings": {"env": {"A": "1"}}}),
    )
    .await
}

pub(crate) async fn detached_call(
    marks: Marks,
    method: &'static str,
    params: fn(&Path) -> Value,
) -> (Value, usize) {
    let out = tempfile::tempdir().unwrap();
    let reply = out.path().join("child.json");
    let gate = out.path().join("go");
    let run = Run::start_with(Some(Child {
        out: &reply,
        method,
        params: Some(params),
        detach: Some(Detach {
            marks,
            wait_for: &gate,
        }),
    }))
    .await;
    let agent = run
        .user
        .request("agent.spawn", run.spawn_params(None))
        .await
        .unwrap();
    run.saved_conversation(&agent["id"]).await;
    std::fs::write(&gate, "").unwrap();
    let reply = reply_at(&reply).await;
    let agents = run.agents().await;
    (reply, agents)
}

#[tokio::test]
async fn dc12501a_a_detached_child_is_refused_what_its_agent_is_refused() {
    let (reply, agents) = detached_spawn_with_settings(Marks::Own).await;
    assert_eq!(reply["error"]["code"], FORBIDDEN, "{reply}");
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("settings")
    );
    assert_eq!(agents, 1, "only the user's Agent");
}

#[tokio::test]
async fn dc12501b_a_detached_child_of_an_ended_agent_is_not_the_user() {
    let (reply, agents) = detached_spawn_with_settings(Marks::Named("gone")).await;
    assert_eq!(reply["error"]["code"], FORBIDDEN, "{reply}");
    assert_eq!(agents, 1, "only the user's Agent");
}

#[tokio::test]
async fn dc12501c_the_same_child_without_marks_is_the_user() {
    let (reply, agents) = detached_spawn_with_settings(Marks::Removed).await;
    assert!(reply.get("error").is_none(), "{reply}");
    assert_eq!(agents, 2, "the user's Agent and the child's");
}

#[tokio::test]
async fn dc12548a_a_child_of_a_detached_shell_is_refused_what_its_agent_is_refused() {
    let (reply, agents) = detached_spawn_with_settings(Marks::Parent).await;
    assert_eq!(reply["error"]["code"], FORBIDDEN, "{reply}");
    assert_eq!(agents, 1, "only the user's Agent");
}
