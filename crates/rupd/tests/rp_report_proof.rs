use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const AGENT: &str = r#"
import json,os,socket,sys,time
s=socket.socket(socket.AF_UNIX);s.settimeout(30);s.connect(sys.argv[1]);f=s.makefile('rb')
def call(id,method,p):
 s.sendall((json.dumps({'jsonrpc':'2.0','id':id,'method':method,'params':p})+'\n').encode());return json.loads(f.readline())
agent=os.environ['ROUNDUP_AGENT']
call(1,'daemon.identify',{'actor':{'kind':'agent','id':agent,'parent':None}})
call(8,'agent.signal',{'id':agent,'attempt':'1','payload':{'hook_event_name':'SessionStart','source':'startup'}})
latest=None
while latest is None:
 ds=call(2,'agent.instructions',{'id':agent}).get('result',{}).get('deliveries',[])
 if ds and ds[-1]['state']=='submitted':latest=ds[-1]
 elif ds:call(9,'agent.signal',{'id':agent,'attempt':ds[-1]['attempt'],'payload':{'hook_event_name':'UserPromptSubmit','prompt':'Do it.'}})
 time.sleep(0.02)
open('delivery.tmp','w').write(latest['id']);os.rename('delivery.tmp','delivery')
n=0
while True:
 name='cmd-%d.json'%n
 if not os.path.exists(name):
  time.sleep(0.02);continue
 request=json.load(open(name))
 reply=call(100+n,request['method'],request['params'])
 open('out.tmp','w').write(json.dumps(reply));os.rename('out.tmp','out-%d.json'%n)
 n+=1
"#;

const BOUND: Duration = Duration::from_secs(30);

struct Run {
    user: Client,
    job: String,
    delivery: String,
    sent: std::cell::Cell<usize>,
    dir: std::path::PathBuf,
    _dir: tempfile::TempDir,
    _server: tokio::task::JoinHandle<()>,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        let fake = project.join("fake-claude");
        let socket = project.join("rupd.sock");
        std::fs::write(
            &fake,
            format!("#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nif [ \"$1\" = -p ]; then exit 1; fi\nexec python3 \"$(dirname \"$0\")/agent.py\" '{}'\n", socket.display()),
        )
        .unwrap();
        std::fs::write(project.join("agent.py"), AGENT).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rup = project.join("rup");
        std::fs::write(&rup, "").unwrap();
        let launcher = agents::claude_code::Launcher::new(
            fake.to_str().unwrap(),
            project.join("claude.json"),
            rup,
            None,
        );
        let (daemon, watchers) =
            rupd::test_support::daemon_with_clock(project, &project.join("data"), launcher, || 1);
        let daemon = Arc::new(daemon);
        let listener = UnixListener::bind(&socket).unwrap();
        let server = tokio::spawn(async move {
            let _ = rupd::serve(listener, daemon, watchers).await;
        });
        let user = Client::connect(&socket).await.unwrap();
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
                json!({"name":"sweep","parent":door,"cwd":project,"role":"job","prompt":"Do it.",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        let job = node["id"].as_str().unwrap().to_owned();
        let delivery = tokio::time::timeout(BOUND, async {
            loop {
                if let Ok(id) = std::fs::read_to_string(project.join("delivery")) {
                    return id;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the delivery is submitted");
        Self {
            user,
            job,
            delivery,
            sent: std::cell::Cell::new(0),
            dir: project.to_path_buf(),
            _dir: dir,
            _server: server,
        }
    }

    async fn report(&self, key: &str, check: Value) -> Value {
        let params = json!({"id":self.job,"key":key,"delivery":self.delivery,"result":"done","next":"",
            "state":"reported","target":{"id":"t","revision":"1"},"check":check});
        let n = self.sent.get();
        self.sent.set(n + 1);
        std::fs::write(
            self.dir.join(format!("cmd-{n}.json")),
            json!({"method":"message.report","params":params}).to_string(),
        )
        .unwrap();
        let out = self.dir.join(format!("out-{n}.json"));
        let reply = tokio::time::timeout(BOUND, async {
            loop {
                if let Ok(text) = std::fs::read_to_string(&out) {
                    return text;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the report is answered");
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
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

    async fn pick(&self) {
        self.user
            .request(
                "pad.pick",
                json!({"name":"notes","block":BLOCK,"letter":"B","body":"picked B"}),
            )
            .await
            .unwrap();
    }
}

const BLOCK: &str = "pick 1 under “Colors”";
const PAD: &str = "## Colors\n\n````pick\nagent: nobody\n--- Red\n--- Blue\n````\n";

fn pad_pick() -> Value {
    json!({"kind":"pad-pick","pad":"notes","block":BLOCK})
}

#[tokio::test]
async fn rp1_a_report_records_its_check_on_arrival_and_a_replay_records_none() {
    let run = Run::start().await;
    let first = run
        .report("k", json!({"kind":"unsupported","source":"s"}))
        .await;
    let id = first["report"].as_str().unwrap();
    let seen = run.observations(id, 1).await;
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0]["verdict"], "unknown");
    let replay = run
        .report("k", json!({"kind":"unsupported","source":"s"}))
        .await;
    assert_eq!(replay["report"], first["report"]);
    assert_eq!(run.observed(id).await.len(), 1);
}

#[tokio::test]
async fn rp1_a_pr_checks_report_on_a_head_without_a_pr_records_unknown() {
    let run = Run::start().await;
    let report = run
        .report(
            "k",
            json!({"kind":"pr-checks","repository":"github.com/a/b","number":7,"head":"1"}),
        )
        .await;
    let seen = run
        .observations(report["report"].as_str().unwrap(), 1)
        .await;
    assert_eq!(seen[0]["verdict"], "unknown", "{seen:?}");
}

#[tokio::test]
async fn rp2_the_report_reply_does_not_wait_on_the_check() {
    let run = Run::start().await;
    let reply = run.report("k", pad_pick()).await;
    assert!(run.observed(reply["report"].as_str().unwrap()).await.len() <= 1);
}

#[tokio::test]
async fn rp3_a_pad_pick_by_the_user_passes() {
    let run = Run::start().await;
    run.pad(PAD).await;
    run.pick().await;
    let report = run.report("k", pad_pick()).await;
    let seen = run
        .observations(report["report"].as_str().unwrap(), 1)
        .await;
    assert_eq!(seen[0]["verdict"], "passed", "{seen:?}");
}

#[tokio::test]
async fn rp3_no_pick_or_no_pad_stays_unknown_and_a_later_pick_passes_on_verify() {
    let run = Run::start().await;
    let gone = run.report("gone", pad_pick()).await;
    let seen = run.observations(gone["report"].as_str().unwrap(), 1).await;
    assert_eq!(seen[0]["verdict"], "unknown", "{seen:?}");
    run.pad(PAD).await;
    let none = run.report("none", pad_pick()).await;
    let id = none["report"].as_str().unwrap();
    let seen = run.observations(id, 1).await;
    assert_eq!(seen[0]["verdict"], "unknown");
    assert!(
        seen[0]["cause"]
            .as_str()
            .unwrap()
            .contains(&format!("no pick by the user in {BLOCK}")),
        "{seen:?}"
    );
    run.pick().await;
    let verified = run
        .user
        .request("message.verifyResult", json!({"id":run.job,"report":id}))
        .await
        .unwrap();
    assert_eq!(verified["verdict"], "passed");
}

#[tokio::test]
async fn rp4_an_unknown_check_still_counts_as_a_report() {
    let run = Run::start().await;
    let report = run.report("k", pad_pick()).await;
    run.observations(report["report"].as_str().unwrap(), 1)
        .await;
    let progress = run
        .user
        .request("message.progress", json!({"id":run.job}))
        .await
        .unwrap();
    assert_eq!(progress["results"].as_array().unwrap().len(), 1);
}
