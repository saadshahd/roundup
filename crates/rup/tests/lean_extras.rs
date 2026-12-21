#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(dead_code)]

#[path = "e2e/daemon.rs"]
mod daemon;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use contracts::agent::RailNode;
use contracts::{Actor, ActorKind, IdentifyParams, Kind, Status};
use daemon::{Project, rail_tree, start};
use rpc::{Client, code};
use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(30);

struct Run {
    project: Project,
    log: PathBuf,
}

fn run() -> Run {
    let log = tempfile::tempdir().unwrap().keep().join("launches");
    Run {
        project: start(&[("FAKE_CLAUDE_LAUNCH_LOG", log.to_str().unwrap())]),
        log,
    }
}

impl Run {
    fn launches(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.log)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn launches_after(&self, count: usize) -> Vec<Value> {
        let deadline = Instant::now() + BOUND;
        while Instant::now() < deadline {
            let launches = self.launches();
            if launches.len() >= count {
                return launches;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("fewer than {count} launches: {:?}", self.launches());
    }

    fn root(&self) -> PathBuf {
        self.project.dir.path().to_path_buf()
    }

    fn user_dir(&self) -> PathBuf {
        self.root().join("claude-config")
    }

    async fn spawn(&self, client: &Client, extra: Value) -> Result<RailNode, rpc::RpcError> {
        let mut params = json!({ "cwd": self.root() });
        params
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        let node = client.request("agent.spawn", params).await?;
        Ok(serde_json::from_value(node).unwrap())
    }

    async fn idle(&self, client: &Client, id: &str) {
        self.status_when(client, id, |s| s.kind == Kind::Idle, "never went idle")
            .await;
    }

    async fn finished_first_turn(&self, client: &Client, id: &str) {
        self.status_when(
            client,
            id,
            |s| s.kind == Kind::Idle && s.finished != "0",
            "never finished its first turn",
        )
        .await;
    }

    async fn starting(&self, client: &Client, id: &str) {
        self.status_when(
            client,
            id,
            |s| s.label == "starting",
            "never showed its new Attempt starting",
        )
        .await;
    }

    async fn status_when(
        &self,
        client: &Client,
        id: &str,
        want: impl Fn(&Status) -> bool,
        failure: &str,
    ) {
        let deadline = Instant::now() + BOUND;
        let mut last = None;
        while Instant::now() < deadline {
            let node = rail_tree(client)
                .await
                .into_iter()
                .find(|node| node.id == id)
                .unwrap();
            if node.status().is_some_and(&want) {
                return;
            }
            last = node.status().cloned();
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("{id} {failure}; last status {last:?}");
    }

    fn known_extras(&self) {
        let skill = self.root().join(".claude/skills/zzskill");
        std::fs::create_dir_all(&skill).unwrap();
        std::fs::write(skill.join("SKILL.md"), "---\nname: zzskill\n---\n").unwrap();
        let plugin = self.root().join("zzplug-install");
        std::fs::create_dir_all(&plugin).unwrap();
        std::fs::create_dir_all(self.user_dir().join("plugins")).unwrap();
        std::fs::write(
            self.user_dir().join("plugins/installed_plugins.json"),
            json!({"version": 2, "plugins": {"zzplug@market": [{"installPath": plugin}]}})
                .to_string(),
        )
        .unwrap();
        std::fs::write(
            self.user_dir().join(".claude.json"),
            json!({"mcpServers": {"zzserver": {"type": "http", "url": "https://example.test"}}})
                .to_string(),
        )
        .unwrap();
    }
}

async fn as_agent(project: &Project, node: &RailNode) -> Client {
    let client = project.client().await;
    client
        .request(
            "daemon.identify",
            IdentifyParams {
                actor: Actor {
                    kind: ActorKind::Agent,
                    id: node.id.clone(),
                    parent: None,
                },
            },
        )
        .await
        .unwrap();
    client
}

fn argv(launch: &Value) -> Vec<&str> {
    launch["argv"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect()
}

fn after<'a>(argv: &[&'a str], flag: &str) -> Option<&'a str> {
    let at = argv.iter().position(|arg| *arg == flag)?;
    argv.get(at + 1).copied()
}

#[tokio::test]
async fn lc6_a_user_started_agent_keeps_the_users_setup() {
    let run = run();
    let user = run.project.client().await;
    let node = run.spawn(&user, json!({})).await.unwrap();
    let launch = &run.launches_after(1).await[0];
    let args = argv(launch);
    for flag in [
        "--setting-sources",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--tools",
    ] {
        assert!(!args.contains(&flag), "{flag}");
    }
    assert!(args.contains(&"--settings") && args.contains(&"--mcp-config"));
    let refused = run
        .spawn(&user, json!({ "scout": true }))
        .await
        .unwrap_err();
    assert_eq!(refused.code, code::INVALID_PARAMS);
    let refused = run
        .spawn(&user, json!({ "extras": { "skills": ["x"] } }))
        .await
        .unwrap_err();
    assert_eq!(refused.code, code::INVALID_PARAMS);
    assert_eq!(rail_tree(&user).await.len(), 1, "{}", node.id);
}

#[tokio::test]
async fn lc4_an_agents_scout_and_worker_start_lean() {
    let run = run();
    let user = run.project.client().await;
    let parent = run.spawn(&user, json!({})).await.unwrap();
    run.idle(&user, &parent.id).await;
    let door = as_agent(&run.project, &parent).await;
    run.spawn(&door, json!({ "scout": true, "role": "job" }))
        .await
        .unwrap();
    run.spawn(&door, json!({ "role": "job" })).await.unwrap();
    let launches = run.launches_after(3).await;
    let (mut scout, mut worker): (Vec<_>, Vec<_>) = launches[..3]
        .iter()
        .map(argv)
        .filter(|args| {
            after(args, "--settings")
                .is_some_and(|path| !path.ends_with(&format!("/{}.settings.json", parent.id)))
        })
        .partition(|args| after(args, "--tools").is_some());
    assert_eq!((scout.len(), worker.len()), (1, 1));
    let (scout, worker) = (scout.remove(0), worker.remove(0));
    assert_eq!(
        after(&scout, "--tools"),
        Some("Read,Grep,Glob,Write,Edit,Bash,ToolSearch,AskUserQuestion")
    );
    assert_eq!(after(&worker, "--tools"), None);
    for lean in [&scout, &worker] {
        assert!(!lean.contains(&"--disable-slash-commands"));
        assert!(!lean.contains(&"--setting-sources"));
        assert!(!lean.contains(&"--strict-mcp-config"));
    }
}

#[tokio::test]
async fn lc7_a_known_extra_joins_the_start() {
    let run = run();
    run.known_extras();
    let user = run.project.client().await;
    let parent = run.spawn(&user, json!({})).await.unwrap();
    run.idle(&user, &parent.id).await;
    let door = as_agent(&run.project, &parent).await;
    let names = door.request("agent.extras", Value::Null).await.unwrap();
    assert_eq!(
        names,
        json!({"skills": ["zzskill"], "plugins": ["zzplug@market"], "mcp": ["computer-use", "zzserver"]})
    );
    run.spawn(
        &door,
        json!({ "scout": true, "role": "job", "extras": {
            "skills": ["zzskill"], "plugins": ["zzplug"], "mcp": ["zzserver"] } }),
    )
    .await
    .unwrap();
    let launches = run.launches_after(2).await;
    let args = argv(&launches[1]);
    assert!(!args.contains(&"--disable-slash-commands"));
    let dirs: Vec<&str> = args
        .windows(2)
        .filter(|pair| pair[0] == "--plugin-dir")
        .map(|pair| pair[1])
        .collect();
    assert!(
        dirs.iter().any(|dir| dir.ends_with("zzplug-install")),
        "{dirs:?}"
    );
    assert!(
        dirs.iter()
            .any(|dir| std::path::Path::new(dir).join("skills/zzskill").exists())
    );
    let config: Value = serde_json::from_str(
        &std::fs::read_to_string(after(&args, "--mcp-config").unwrap()).unwrap(),
    )
    .unwrap();
    assert_eq!(
        config["mcpServers"]["zzserver"]["url"],
        "https://example.test"
    );
}

#[tokio::test]
async fn lc7_an_unknown_extra_fails_the_start_and_is_named() {
    let run = run();
    run.known_extras();
    let user = run.project.client().await;
    let parent = run.spawn(&user, json!({})).await.unwrap();
    run.idle(&user, &parent.id).await;
    let door = as_agent(&run.project, &parent).await;
    let before = rail_tree(&user).await.len();
    let err = run
        .spawn(
            &door,
            json!({ "extras": { "skills": ["zzskill", "ghost"], "mcp": ["nowhere"] } }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("skill ghost") && err.message.contains("mcp server nowhere"));
    assert!(!err.message.contains("skill zzskill"));
    assert_eq!(rail_tree(&user).await.len(), before);
    assert_eq!(run.launches().len(), 1, "nothing started");
}

#[tokio::test]
async fn lc31_extras_for_a_user_started_agent_succeed_without_a_relaunch() {
    let run = run();
    run.known_extras();
    let user = run.project.client().await;
    let node = run.spawn(&user, json!({})).await.unwrap();
    run.idle(&user, &node.id).await;
    let added = user
        .request(
            "agent.extras_add",
            json!({ "id": node.id, "extras": { "plugins": ["zzplug"] } }),
        )
        .await
        .unwrap();
    assert_eq!(added["id"], node.id.as_str(), "{added}");
    assert_eq!(run.launches().len(), 1, "no relaunch");
}

#[tokio::test]
async fn lc31_an_unknown_extra_for_a_user_started_agent_is_invalid_params() {
    let run = run();
    run.known_extras();
    let user = run.project.client().await;
    let node = run.spawn(&user, json!({})).await.unwrap();
    run.idle(&user, &node.id).await;
    let err = user
        .request(
            "agent.extras_add",
            json!({ "id": node.id, "extras": { "plugins": ["ghost"] } }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("plugin ghost"), "{}", err.message);
    assert_eq!(run.launches().len(), 1);
}

#[tokio::test]
async fn lc8_a_missing_extra_relaunches_with_resume_and_snapshot_off() {
    let run = run();
    run.known_extras();
    let user = run.project.client().await;
    let parent = run.spawn(&user, json!({})).await.unwrap();
    run.idle(&user, &parent.id).await;
    let door = as_agent(&run.project, &parent).await;
    let child = run
        .spawn(&door, json!({ "scout": true, "role": "job" }))
        .await
        .unwrap();
    run.idle(&user, &child.id).await;

    let err = door
        .request(
            "agent.extras_add",
            json!({ "id": child.id, "extras": { "plugins": ["ghost"] } }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert_eq!(run.launches().len(), 2, "the child keeps running");
    run.idle(&user, &child.id).await;

    daemon::poll_until("the session id to reach the Daemon", async || {
        let added = door
            .request(
                "agent.extras_add",
                json!({ "id": child.id, "extras": { "plugins": ["zzplug"] } }),
            )
            .await;
        match added {
            Ok(_) => Some(()),
            Err(err) if err.code == code::CONFLICT => None,
            Err(err) => panic!("{err}"),
        }
    })
    .await;
    let launches = run.launches_after(3).await;
    let args = argv(&launches[2]);
    assert!(after(&args, "--resume").is_some());
    assert_eq!(after(&args, "--system-prompt-snapshot"), Some("off"));
    assert_eq!(
        after(&args, "--tools"),
        Some("Read,Grep,Glob,Write,Edit,Bash,ToolSearch,AskUserQuestion")
    );
    assert!(
        args.windows(2)
            .any(|pair| pair[0] == "--plugin-dir" && pair[1].ends_with("zzplug-install"))
    );
    run.idle(&user, &child.id).await;
    user.request("agent.stop", json!({ "id": child.id }))
        .await
        .unwrap();
    user.request("agent.resume", json!({ "id": child.id }))
        .await
        .unwrap();
    let launches = run.launches_after(4).await;
    let args = argv(&launches[3]);
    assert!(after(&args, "--resume").is_some());
    assert!(!args.contains(&"--system-prompt-snapshot"));
    assert!(
        args.windows(2)
            .any(|pair| pair[0] == "--plugin-dir" && pair[1].ends_with("zzplug-install"))
    );
}

const HELD_REPORT: &str = r#"
import json,os,socket,sys,time
id=os.environ['ROUNDUP_AGENT']
while not os.path.exists(sys.argv[1]):time.sleep(.02)
s=socket.socket(socket.AF_UNIX);s.settimeout(10);s.connect(os.environ['RUPD_SOCKET']);f=s.makefile('rb')
n=0
def wire(method,p):
 global n
 n+=1;s.sendall((json.dumps({'jsonrpc':'2.0','id':n,'method':method,'params':p})+'\n').encode())
 while True:
  r=json.loads(f.readline())
  if r.get('id')==n:return r
wire('daemon.identify',{'actor':{'kind':'agent','id':id,'parent':None}})
ins=wire('agent.instructions',{'id':id})['result']
ds=[d for d in ins['deliveries'] if d['state']=='submitted']
if not ds:sys.exit(0)
r=wire('message.report',{'project':ins['project'],'id':id,'key':'out','delivery':ds[-1]['id'],'target':{'id':'out','revision':'v1'},'result':'Done.','next':'','state':'reported','check':{'kind':'unsupported','source':'none'}})
open(sys.argv[2],'w').write(json.dumps(r))
"#;

struct Relaunched {
    run: Run,
    user: Client,
    door: Client,
    door_id: String,
    child: RailNode,
    go: PathBuf,
    reported: PathBuf,
    hold: PathBuf,
}

async fn relaunch_job() -> Relaunched {
    let out = tempfile::tempdir().unwrap().keep();
    let (go, reported, hold) = (out.join("go"), out.join("reported"), out.join("hold"));
    let launches = out.join("launches");
    let prompts = out.join("prompts");
    let process = json!(["python3", "-c", HELD_REPORT, go, reported]).to_string();
    let project = start(&[
        ("FAKE_CLAUDE_LAUNCH_LOG", launches.to_str().unwrap()),
        ("FAKE_CLAUDE_PROMPT_LOG", prompts.to_str().unwrap()),
        ("FAKE_CLAUDE_CHILD_PROCESS", &process),
        ("FAKE_CLAUDE_SESSION_HOLD", hold.to_str().unwrap()),
    ]);
    let run = Run {
        project,
        log: launches,
    };
    run.known_extras();
    let user = run.project.client().await;
    let door_id = user
        .request(
            "rail.createWorkstream",
            json!({"name": "team", "parent": null, "order": {"kind": "work", "ask": "Coordinate", "limits": []}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    user.request("rail.startDoor", json!({"id": door_id}))
        .await
        .unwrap();
    run.idle(&user, &door_id).await;
    let door_node = rail_tree(&user)
        .await
        .into_iter()
        .find(|node| node.id == door_id)
        .unwrap();
    let door = as_agent(&run.project, &door_node).await;
    let child = run
        .spawn(
            &door,
            json!({"scout": true, "role": "job", "parent": door_id, "name": "sub",
                "order": {"kind": "work", "ask": "Fix login", "limits": []}}),
        )
        .await
        .unwrap();
    run.finished_first_turn(&user, &child.id).await;
    for i in 0..2 {
        let todo = user
            .request(
                "todo.create",
                json!({"title": format!("owned {i}"),
                    "owner": {"kind": "agent", "id": child.id, "parent": door_id}}),
            )
            .await
            .unwrap();
        user.request("todo.move", json!({"id": todo["id"], "home": door_id}))
            .await
            .unwrap();
    }
    Relaunched {
        run,
        user,
        door,
        door_id,
        child,
        go,
        reported,
        hold,
    }
}

impl Relaunched {
    async fn add_extras(&self) {
        daemon::poll_until("the session id to reach the Daemon", async || {
            let added = self
                .door
                .request(
                    "agent.extras_add",
                    json!({ "id": self.child.id, "extras": { "plugins": ["zzplug"] } }),
                )
                .await;
            match added {
                Ok(_) => Some(()),
                Err(err) if err.code == code::CONFLICT => None,
                Err(err) => panic!("{err}"),
            }
        })
        .await;
    }

    async fn door_facts(&self, tag: &str) -> Vec<String> {
        self.user
            .request("todo.create", json!({"title": "pass"}))
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(500)).await;
        self.user
            .request("message.list", json!({"to": self.door_id}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|m| m["body"].as_str())
            .filter(|body| body.starts_with(tag))
            .map(str::to_owned)
            .collect()
    }
}

#[tokio::test]
async fn lc30_a_relaunched_job_reports_its_instruction() {
    let job = relaunch_job().await;
    std::fs::write(&job.hold, "").unwrap();
    job.add_extras().await;
    job.run.idle(&job.user, &job.child.id).await;
    std::fs::write(&job.go, "").unwrap();
    daemon::poll_until("the relaunched child's report", async || {
        std::fs::read_to_string(&job.reported).ok()
    })
    .await;
    let answer: Value =
        serde_json::from_str(&std::fs::read_to_string(&job.reported).unwrap()).unwrap();
    assert!(answer.get("error").is_none(), "{answer}");
    assert_eq!(answer["result"]["request"]["key"], "out", "{answer}");
}

#[tokio::test]
async fn lc30_a_relaunch_for_extras_sends_no_ended_fact() {
    let job = relaunch_job().await;
    std::fs::write(&job.hold, "").unwrap();
    job.add_extras().await;
    job.run.idle(&job.user, &job.child.id).await;
    let ended = job.door_facts("[ended]").await;
    assert!(ended.is_empty(), "{ended:?}");
    let todos = job.user.request("todo.list", Value::Null).await.unwrap();
    let open = todos
        .as_array()
        .unwrap()
        .iter()
        .filter(|todo| todo["owner"]["id"] == job.child.id.as_str() && todo["done"] != true)
        .count();
    assert_eq!(open, 2, "{todos}");
}

#[tokio::test]
async fn lc30_a_relaunched_child_answers_resume_and_prompt_from_its_new_attempt() {
    let job = relaunch_job().await;
    let before = job.child.attempt().map(|a| a.as_str().to_owned());
    let adding = job.add_extras();
    let meanwhile = async {
        job.run.launches_after(3).await;
        job.run.starting(&job.user, &job.child.id).await;
        let resume = job
            .user
            .request("agent.resume", json!({"id": job.child.id}))
            .await
            .unwrap_err();
        assert_eq!(resume.code, code::CONFLICT, "{resume}");
        let prompt = job
            .user
            .request("agent.prompt", json!({"id": job.child.id, "text": "go on"}))
            .await
            .unwrap();
        assert_eq!(prompt["waiting"], true, "{prompt}");
        std::fs::write(&job.hold, "").unwrap();
    };
    tokio::join!(adding, meanwhile);
    daemon::poll_until("the new Attempt to be idle", async || {
        rail_tree(&job.user)
            .await
            .into_iter()
            .find(|node| node.id == job.child.id)
            .filter(|node| {
                node.attempt().map(|a| a.as_str().to_owned()) != before
                    && node.status().is_some_and(|s| s.kind == Kind::Idle)
            })
    })
    .await;
    let again = job
        .user
        .request("agent.resume", json!({"id": job.child.id}))
        .await
        .unwrap_err();
    assert_eq!(again.code, code::CONFLICT, "{again}");
    daemon::poll_until("the new Attempt's first Steer to finish", async || {
        let sent = job
            .user
            .request("agent.prompt", json!({"id": job.child.id, "text": "go on"}))
            .await;
        match sent {
            Ok(reply) if reply["waiting"] == true => None,
            Ok(_) => Some(()),
            Err(err) => panic!("{err}"),
        }
    })
    .await;
    assert_eq!(job.run.launches().len(), 3);
}
