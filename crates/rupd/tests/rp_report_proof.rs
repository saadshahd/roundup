use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use crate::fake_github::git;
use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const AGENT: &str = r#"
import json,os,socket,sys,time
s=socket.socket(socket.AF_UNIX);s.settimeout(30);s.connect(sys.argv[1]);f=s.makefile('rb')
def call(id,method,p):
 s.sendall((json.dumps({'jsonrpc':'2.0','id':id,'method':method,'params':p})+'\n').encode());return json.loads(f.readline())
agent=os.environ['ROUNDUP_AGENT']
root=sys.argv[2]
call(1,'daemon.identify',{'actor':{'kind':'agent','id':agent,'parent':None}})
call(8,'agent.signal',{'id':agent,'attempt':'1','payload':{'hook_event_name':'SessionStart','session_id':'00000000-0000-4000-8000-000000000006','source':'startup'}})
latest=None
noted.wait(30)
while latest is None:
 ds=call(2,'agent.instructions',{'id':agent}).get('result',{}).get('deliveries',[])
 if ds and ds[0]['state']=='submitted':latest=ds[0]
 elif ds:call(9,'agent.signal',{'id':agent,'attempt':ds[0]['attempt'],'payload':{'hook_event_name':'UserPromptSubmit','prompt':'Do it.'}})
 time.sleep(0.02)
open(root+'/delivery.tmp','w').write(latest['id']);os.rename(root+'/delivery.tmp',root+'/delivery')
n=0
while True:
 name=root+'/cmd-%d.json'%n
 if not os.path.exists(name):
  time.sleep(0.02);continue
 request=json.load(open(name))
 reply=call(100+n,request['method'],request['params'])
 open(root+'/out.tmp','w').write(json.dumps(reply));os.rename(root+'/out.tmp',root+'/out-%d.json'%n)
 n+=1
"#;

const BOUND: Duration = Duration::from_secs(30);

struct Run {
    user: Client,
    daemon: Arc<rupd::Daemon>,
    job: String,
    delivery: String,
    sent: std::cell::Cell<usize>,
    dir: std::path::PathBuf,
    _dir: tempfile::TempDir,
    _server: tokio::task::JoinHandle<()>,
}

fn executable(path: &Path, body: &str) {
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

async fn read_when_written(path: PathBuf) -> String {
    tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&path) {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the Agent writes {}", path.display()))
}

fn forge(project: &Path) -> String {
    std::fs::write(project.join("seed"), "").unwrap();
    git(project, &["init", "-q", "-b", "main"]);
    git(project, &["add", "seed"]);
    git(project, &["commit", "-q", "-m", "seed"]);
    git(
        project,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/widgets.git",
        ],
    );
    git(project, &["rev-parse", "HEAD"])
}

impl Run {
    async fn start() -> Self {
        Self::open(None).await
    }

    async fn open(forge_check: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        let fake = project.join("fake-claude");
        let socket = project.join("rupd.sock");
        executable(
            &fake,
            &format!(
                "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nif [ \"$1\" = -p ]; then exit 1; fi\nexec python3 '{0}/agent.py' '{1}' '{0}' \"$@\"\n",
                project.display(),
                socket.display()
            ),
        );
        std::fs::write(
            project.join("agent.py"),
            [include_str!("support/fake_inbox.py"), AGENT].concat(),
        )
        .unwrap();
        let rup = project.join("rup");
        std::fs::write(&rup, "").unwrap();
        let launcher = agents::claude_code::Launcher::new(
            fake.to_str().unwrap(),
            project.join("claude.json"),
            rup,
            None,
        );
        let data = project.join("data");
        let (daemon, watchers) = match forge_check {
            Some(conclusion) => {
                forge(project);
                let gh = project.join("gh");
                executable(&gh, include_str!("support/fake_pr.sh"));
                std::fs::write(project.join("gh.check"), conclusion).unwrap();
                rupd::test_support::daemon_with_gh(project, &data, launcher, gh)
            }
            None => rupd::test_support::daemon_with_clock(project, &data, launcher, || 1),
        };
        let daemon = Arc::new(daemon);
        let listener = UnixListener::bind(&socket).unwrap();
        let served = daemon.clone();
        let server = tokio::spawn(async move {
            let _ = rupd::serve(listener, served, watchers).await;
        });
        let user = Client::connect(&socket).await.unwrap();
        if forge_check.is_some() {
            user.request("project.setWorktrees", json!({"on": true, "check": null}))
                .await
                .unwrap();
        }
        let door = user
            .request("rail.createWorkstream", json!({"name":"Ship"}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let spawner = Client::connect(&socket).await.unwrap();
        spawner
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":door,"parent":null}}),
            )
            .await
            .unwrap();
        let node = spawner
            .request(
                "agent.spawn",
                json!({"name":"sweep","parent":door,"cwd":project,"role":"job","prompt":"Do it.","model":"opus",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        let job = node["id"].as_str().unwrap().to_owned();
        let delivery = read_when_written(project.join("delivery")).await;
        Self {
            user,
            daemon,
            job,
            delivery,
            sent: std::cell::Cell::new(0),
            dir: project.to_path_buf(),
            _dir: dir,
            _server: server,
        }
    }

    async fn end(&self) {
        self.daemon.stop_terminals().await.unwrap();
    }

    async fn agent(&self, method: &str, params: Value) -> Value {
        let n = self.sent.get();
        self.sent.set(n + 1);
        std::fs::write(
            self.dir.join("cmd.tmp"),
            json!({"method":method,"params":params}).to_string(),
        )
        .unwrap();
        std::fs::rename(
            self.dir.join("cmd.tmp"),
            self.dir.join(format!("cmd-{n}.json")),
        )
        .unwrap();
        let reply = read_when_written(self.dir.join(format!("out-{n}.json"))).await;
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert!(reply.get("error").is_none(), "{method}: {reply}");
        reply["result"].clone()
    }

    fn report_params(&self, key: &str, check: Value) -> Value {
        json!({"id":self.job,"key":key,"delivery":self.delivery,"result":"done","next":"",
            "state":"reported","target":{"id":"t","revision":"1"},"check":check})
    }

    async fn report(&self, key: &str, check: Value) -> String {
        let params = self.report_params(key, check);
        self.send(params).await
    }

    async fn send(&self, params: Value) -> String {
        let reply = self.agent("message.report", params).await;
        reply["report"].as_str().unwrap().to_owned()
    }

    async fn publish(&self, key: &str, target: Value) -> Value {
        self.agent(
            "deliverable.publish",
            json!({"key":key,"title":key,"target":target}),
        )
        .await
    }

    async fn verdict(&self, report: &str) -> Value {
        let seen = self.observations(report, 1).await;
        assert_eq!(seen.len(), 1, "{seen:?}");
        seen[0].clone()
    }

    async fn observations(&self, report: &str, at_least: usize) -> Vec<Value> {
        tokio::time::timeout(BOUND, async {
            loop {
                let seen = self.observed(report).await;
                if seen.len() >= at_least {
                    return seen;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the check records its observation")
    }

    async fn observed(&self, report: &str) -> Vec<Value> {
        let progress = self
            .user
            .request("message.progress", json!({"id":self.job}))
            .await
            .unwrap();
        progress["results"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["report"]["report"] == report)
            .map(|r| r["observations"].as_array().unwrap().clone())
            .unwrap_or_default()
    }

    async fn pad(&self, text: &str) {
        self.user
            .request("pad.create", json!({"name":"notes","text":text}))
            .await
            .unwrap();
    }

    fn pick_params(block: &str) -> Value {
        json!({"name":"notes","block":block,"letter":"B","body":"picked B"})
    }

    async fn pick(&self, block: &str) {
        self.user
            .request("pad.pick", Self::pick_params(block))
            .await
            .unwrap();
    }
}

const BLOCK: &str = "pick 1 under “Colors”";
const OTHER: &str = "pick 2 under “Shapes”";
const PAD: &str = "## Colors\n\n````pick\nagent: nobody\n--- Red\n--- Blue\n````\n\n## Shapes\n\n````pick\nagent: nobody\n--- Disc\n--- Cube\n````\n";

fn pad_pick() -> Value {
    json!({"kind":"pad-pick","pad":"notes","block":BLOCK})
}

fn unsupported() -> Value {
    json!({"kind":"unsupported","source":"s"})
}

fn assert_unknown(seen: &Value, cause: &str) {
    assert_eq!(seen["verdict"], "unknown", "{seen}");
    assert!(seen["cause"].as_str().unwrap().contains(cause), "{seen}");
}

async fn pr_checks_verdicts(conclusion: &str, heads: &[&str]) -> Vec<Value> {
    let run = Run::open(Some(conclusion)).await;
    let head = git(&run.dir, &["rev-parse", "HEAD"]);
    tokio::time::timeout(BOUND, async {
        loop {
            let state = run
                .user
                .request("agent.worktreeState", json!({"id":run.job}))
                .await
                .unwrap();
            if state["evidence"]["state"] == "complete" {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Daemon holds the PR's required checks");
    let output = run
        .publish(
            "pr",
            json!({"kind":"external","url":"https://github.com/acme/widgets/pull/23"}),
        )
        .await;
    let mut verdicts = Vec::new();
    for (n, pinned) in heads.iter().enumerate() {
        let pinned = if pinned.is_empty() { &head } else { *pinned };
        let mut params = run.report_params(
            &format!("k{n}"),
            json!({"kind":"pr-checks","repository":"github.com/acme/widgets","number":23,"head":pinned}),
        );
        params["target"]["revision"] = json!(pinned);
        params["output"] = json!({"project":output["project"],"id":output["id"]});
        let report = run.send(params).await;
        verdicts.push(run.verdict(&report).await);
    }
    run.end().await;
    verdicts
}

#[tokio::test]
async fn rp1_a_pr_checks_report_on_a_passing_head_records_one_passed_observation() {
    let seen = pr_checks_verdicts("success", &["", "0000"]).await;
    assert_eq!(seen[0]["verdict"], "passed", "{seen:?}");
    assert_unknown(&seen[1], "the PR head moved from 0000");
}

#[tokio::test]
async fn rp1_a_pr_checks_report_on_a_failing_head_records_unknown() {
    let seen = pr_checks_verdicts("failure", &[""]).await;
    assert_unknown(&seen[0], "a required check did not pass");
}

#[tokio::test]
async fn rp1_a_publication_report_records_passed_or_unknown_by_digest() {
    let run = Run::start().await;
    std::fs::write(run.dir.join("out.txt"), "made").unwrap();
    let output = run
        .publish("out", json!({"kind":"file","path":"out.txt"}))
        .await;
    let sha256 = output["target"]["sha256"].clone();
    for (key, digest, attached, verdict) in [
        ("same", sha256.clone(), true, "passed"),
        ("differs", json!("0".repeat(64)), true, "unknown"),
        ("none", sha256.clone(), false, "unknown"),
    ] {
        let mut params = run.report_params(key, json!({"kind":"publication","sha256":digest}));
        if attached {
            params["output"] = json!({"project":output["project"],"id":output["id"]});
        }
        let report = run.send(params).await;
        assert_eq!(run.verdict(&report).await["verdict"], verdict, "{key}");
    }
    run.end().await;
}

#[tokio::test]
async fn rp1_a_replayed_report_key_records_no_second_observation() {
    let run = Run::start().await;
    run.pad(PAD).await;
    let first = run.report("k", pad_pick()).await;
    assert_eq!(run.verdict(&first).await["verdict"], "unknown");
    run.pick(BLOCK).await;
    assert_eq!(run.report("k", pad_pick()).await, first);
    let later = run.report("later", pad_pick()).await;
    assert_eq!(run.verdict(&later).await["verdict"], "passed");
    assert_eq!(run.verdict(&first).await["verdict"], "unknown");
    run.end().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn rp2_a_report_replies_while_its_check_source_never_answers() {
    let run = Run::start().await;
    let held = rupd::test_support::hold_pads(&run.daemon);
    let report = run.report("k", pad_pick()).await;
    assert_eq!(run.observed(&report).await, Vec::<Value>::new());
    drop(held);
    run.verdict(&report).await;
    run.end().await;
}

#[tokio::test]
async fn rp3_a_pad_pick_by_the_user_passes() {
    let run = Run::start().await;
    run.pad(PAD).await;
    run.pick(BLOCK).await;
    let report = run.report("k", pad_pick()).await;
    assert_eq!(run.verdict(&report).await["verdict"], "passed");
    run.end().await;
}

#[tokio::test]
async fn rp3_a_pad_pick_by_an_agent_or_a_message_or_none_stays_unknown() {
    let run = Run::start().await;
    let cause = format!("no pick by the user in {BLOCK}");
    let gone = run.report("gone", pad_pick()).await;
    assert_unknown(&run.verdict(&gone).await, &cause);
    run.pad(PAD).await;
    let none = run.report("none", pad_pick()).await;
    assert_unknown(&run.verdict(&none).await, &cause);
    run.pick(OTHER).await;
    let elsewhere = run.report("elsewhere", pad_pick()).await;
    assert_unknown(&run.verdict(&elsewhere).await, &cause);
    run.user
        .request(
            "message.send",
            json!({"to":run.job,"body":"The user picked B."}),
        )
        .await
        .unwrap();
    let relayed = run.report("relayed", pad_pick()).await;
    assert_unknown(&run.verdict(&relayed).await, &cause);
    run.agent("pad.pick", Run::pick_params(BLOCK)).await;
    let agent = run.report("agent", pad_pick()).await;
    assert_unknown(&run.verdict(&agent).await, &cause);
    run.pick(BLOCK).await;
    let verified = run
        .user
        .request("message.verifyResult", json!({"id":run.job,"report":agent}))
        .await
        .unwrap();
    assert_eq!(verified["verdict"], "passed");
    run.end().await;
}

async fn assert_the_report_ends_the_job(run: &Run) {
    let day = run
        .user
        .request("agent.callItADay", json!({"scope":"project"}))
        .await
        .unwrap();
    assert_eq!(day["asked"], json!([run.job]), "{day}");
}

#[tokio::test]
async fn rp4_an_unknown_check_still_ends_the_job_as_a_report() {
    let run = Run::start().await;
    let report = run.report("k", unsupported()).await;
    assert_eq!(run.verdict(&report).await["verdict"], "unknown");
    assert_the_report_ends_the_job(&run).await;
    run.end().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn rp4_a_hanging_check_still_ends_the_job() {
    let run = Run::start().await;
    let held = rupd::test_support::hold_pads(&run.daemon);
    run.report("k", pad_pick()).await;
    assert_the_report_ends_the_job(&run).await;
    drop(held);
    run.end().await;
}
