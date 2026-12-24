use crate::child_run;
use child_run::{BOUND, Run as Base};
use rpc::Client;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const AGENT: &str = r#"#!/usr/bin/env python3
import json,os,socket,sys,time,tty
if sys.argv[1:2]==['--version']: print('2.1.300 (Claude Code)'); sys.exit(0)
if sys.argv[1:3]==['plugin','list']: print('[]'); sys.exit(0)
if sys.argv[1:3]==['plugin','test']: print('Q11 runtime hook closure: 1 pass'); sys.exit(0)
if sys.argv[1:2]==['-p']: sys.exit(1)
s=socket.socket(socket.AF_UNIX);s.settimeout(60);s.connect(os.environ['RUPD_SOCKET']);f=s.makefile('rb')
def call(id,method,p):
 s.sendall((json.dumps({'jsonrpc':'2.0','id':id,'method':method,'params':p})+'\n').encode());return json.loads(f.readline())
agent=os.environ['ROUNDUP_AGENT']
call(1,'daemon.identify',{'actor':{'kind':'agent','id':agent,'parent':None}})
call(8,'agent.signal',{'id':agent,'attempt':'1','payload':{'hook_event_name':'SessionStart','source':'startup'}})
call(10,'agent.signal',{'id':agent,'attempt':'1','payload':{'hook_event_name':'Stop'}})
print('READY',flush=True)
tty.setraw(0)
pending=b''
while not pending.endswith(b'\r'):
 data=os.read(0,1)
 if not data: sys.exit(0)
 pending+=data
text=pending.decode().replace('\x1b[200~','').replace('\x1b[201~','').removeprefix('Follow this instruction: ').strip()
latest=None
while latest is None:
 ds=call(2,'agent.instructions',{'id':agent}).get('result',{}).get('deliveries',[])
 if ds and ds[-1]['state']=='submitted':latest=ds[-1]
 elif ds:call(9,'agent.signal',{'id':agent,'attempt':ds[-1]['attempt'],'payload':{'hook_event_name':'UserPromptSubmit','prompt':text}})
 time.sleep(0.02)
open('delivery.tmp','w').write(latest['id']);os.rename('delivery.tmp','delivery-'+agent)
n=0
while True:
 name='cmd-%s-%d.json'%(agent,n)
 if not os.path.exists(name):
  time.sleep(0.02);continue
 request=json.load(open(name))
 reply=call(100+n,request['method'],request['params'])
 open('out.tmp','w').write(json.dumps(reply));os.rename('out.tmp','out-%s-%d.json'%(agent,n))
 n+=1
"#;

const PR: &str = "https://github.com/acme/widgets/pull/23";

const GH: &str = r#"#!/bin/sh
for ep; do :; done
common=$(git rev-parse --path-format=absolute --git-common-dir 2>/dev/null) || exit 1
mode=$(cat "$common/gh-mode" 2>/dev/null)
[ "$mode" = hang ] && exec sleep 30
conclusion=success
[ "$mode" = fail ] && conclusion=failure
pull="{\"number\":23,\"state\":\"open\",\"draft\":false,\"html_url\":\"https://github.com/acme/widgets/pull/23\",\"head\":{\"ref\":\"work\",\"sha\":\"$(git rev-parse HEAD)\"},\"base\":{\"ref\":\"main\",\"sha\":\"0\"},\"auto_merge\":null,\"mergeable\":true}"
case "$ep" in
*"/pulls?"*) body="[$pull]" ;;
*/pulls/*) body="$pull" ;;
*/check-runs*) body="{\"check_runs\":[{\"id\":1,\"name\":\"check\",\"status\":\"completed\",\"conclusion\":\"$conclusion\"}]}" ;;
*/status) body='{"statuses":[]}' ;;
*/rules/branches/*) body='[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"check"}]}}]' ;;
esac
printf 'HTTP/2.0 200 OK\n\n%s' "$body"
"#;

fn git(dir: &Path, args: &[&str]) -> String {
    let done = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
    String::from_utf8_lossy(&done.stdout).trim().to_owned()
}

fn prepare(mode: Option<&'static str>) -> impl FnOnce(&Path) {
    move |dir| {
        let fake = dir.join("claude");
        std::fs::write(&fake, AGENT).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let Some(mode) = mode else { return };
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-q", "-m", "seed"]);
        git(
            dir,
            &[
                "remote",
                "add",
                "origin",
                "https://github.com/acme/widgets.git",
            ],
        );
        std::fs::write(dir.join(".git/gh-mode"), mode).unwrap();
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("gh"), GH).unwrap();
        std::fs::set_permissions(bin.join("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

struct Run {
    base: Base,
    sent: std::cell::Cell<usize>,
    spawner: Client,
    door: String,
    job: String,
    delivery: String,
    at: PathBuf,
}

impl Run {
    async fn start() -> Self {
        Self::begin(Base::start_with(prepare(None)).await, false).await
    }

    async fn forged(mode: &'static str) -> Self {
        Self::begin(Base::start_with(prepare(Some(mode))).await, true).await
    }

    async fn begin(base: Base, worktrees: bool) -> Self {
        if worktrees {
            base.user
                .request("project.setWorktrees", json!({"on": true, "check": null}))
                .await
                .unwrap();
        }
        let door = base
            .user
            .request("rail.createWorkstream", json!({"name":"Ship"}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let spawner = Client::connect(&base.daemon.socket).await.unwrap();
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
                json!({"name":"sweep","parent":door,"cwd":base.dir.path(),"role":"job","prompt":"Do it.",
                    "order":{"kind":"work","ask":"Do it.","limits":[]}}),
            )
            .await
            .unwrap();
        let job = node["id"].as_str().unwrap().to_owned();
        let at = node["worktree"]["path"]
            .as_str()
            .map_or_else(|| base.dir.path().to_path_buf(), PathBuf::from);
        let delivery = tokio::time::timeout(BOUND, async {
            loop {
                if let Ok(id) = std::fs::read_to_string(at.join(format!("delivery-{job}"))) {
                    return id;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the delivery is submitted");
        Self {
            base,
            sent: std::cell::Cell::new(0),
            spawner,
            door,
            job,
            delivery,
            at,
        }
    }

    async fn call(&self, method: &str, params: Value) -> Value {
        let n = self.sent.get();
        self.sent.set(n + 1);
        std::fs::write(
            self.at.join(format!("cmd-{}-{n}.json", self.job)),
            json!({"method":method,"params":params}).to_string(),
        )
        .unwrap();
        let out = self.at.join(format!("out-{}-{n}.json", self.job));
        let reply = tokio::time::timeout(BOUND, async {
            loop {
                if let Ok(text) = std::fs::read_to_string(&out) {
                    return text;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the call is answered");
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert!(reply.get("error").is_none(), "{reply}");
        reply["result"].clone()
    }

    async fn report(&self, key: &str, check: Value) -> Value {
        self.report_of(key, check, "1", None).await
    }

    async fn report_of(
        &self,
        key: &str,
        check: Value,
        revision: &str,
        output: Option<&Value>,
    ) -> Value {
        let mut params = json!({"id":self.job,"key":key,"delivery":self.delivery,"result":"done","next":"",
            "state":"reported","target":{"id":"t","revision":revision},"check":check});
        if let Some(output) = output {
            params["output"] = json!({"project":output["project"],"id":output["id"]});
        }
        self.call("message.report", params).await
    }

    async fn publish_file(&self, name: &str, bytes: &[u8]) -> Value {
        std::fs::write(self.at.join(name), bytes).unwrap();
        self.call(
            "deliverable.publish",
            json!({"key":name,"title":name,"target":{"kind":"file","path":name}}),
        )
        .await
    }

    async fn publish_pr(&self) -> Value {
        self.call(
            "deliverable.publish",
            json!({"key":"pr","title":"PR","target":{"kind":"external","url":PR}}),
        )
        .await
    }

    fn head(&self) -> String {
        git(&self.at, &["rev-parse", "HEAD"])
    }

    fn pr_checks(&self) -> Value {
        json!({"kind":"pr-checks","repository":"github.com/acme/widgets","number":23,"head":self.head()})
    }

    async fn pr_report(&self, key: &str) -> Value {
        let output = self.publish_pr().await;
        self.report_of(key, self.pr_checks(), &self.head(), Some(&output))
            .await
    }

    async fn evidence_read(&self) {
        tokio::time::timeout(BOUND, async {
            loop {
                let state = self
                    .base
                    .user
                    .request("agent.worktreeState", json!({"id":self.job}))
                    .await
                    .unwrap();
                if state["evidence"]["state"] == "complete" {
                    return;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("the required checks are read");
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
            .base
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

    async fn pad(&self, name: &str) {
        self.base
            .user
            .request("pad.create", json!({"name":name,"text":PAD}))
            .await
            .unwrap();
    }

    async fn pick(&self, who: &Client, name: &str) {
        who.request(
            "pad.pick",
            json!({"name":name,"block":BLOCK,"letter":"B","body":"picked B"}),
        )
        .await
        .unwrap();
    }

    async fn unreported(&self) -> bool {
        let cleared = self
            .spawner
            .request(
                "workstream.clear_finished",
                json!({"id":self.door,"agents":[self.job]}),
            )
            .await
            .unwrap();
        cleared["refused"]
            .as_array()
            .unwrap()
            .iter()
            .any(|r| r["reason"] == "unreported")
    }

    async fn kept_by_a_day(&self) -> Vec<Value> {
        let day = self
            .base
            .user
            .request("agent.callItADay", json!({"scope":"project"}))
            .await
            .unwrap();
        day["kept"].as_array().unwrap().clone()
    }
}

const BLOCK: &str = "pick 1 under “Colors”";
const PAD: &str = "## Colors\n\n````pick\nagent: nobody\n--- Red\n--- Blue\n````\n";

fn pad_pick(pad: &str) -> Value {
    json!({"kind":"pad-pick","pad":pad,"block":BLOCK})
}

fn unsupported() -> Value {
    json!({"kind":"unsupported","source":"s"})
}

#[tokio::test]
async fn rp1_a_pr_checks_report_on_a_passing_head_records_one_passed_observation() {
    let run = Run::forged("pass").await;
    run.evidence_read().await;
    let report = run.pr_report("k").await;
    let id = report["report"].as_str().unwrap();
    let seen = run.observations(id, 1).await;
    assert_eq!(seen[0]["verdict"], "passed", "{seen:?}");
    assert_eq!(run.observed(id).await.len(), 1);
}

#[tokio::test]
async fn rp1_a_pr_checks_report_on_a_failing_head_records_unknown() {
    let run = Run::forged("fail").await;
    run.evidence_read().await;
    let report = run.pr_report("k").await;
    let seen = run
        .observations(report["report"].as_str().unwrap(), 1)
        .await;
    assert_eq!(seen[0]["verdict"], "unknown", "{seen:?}");
    assert!(
        seen[0]["cause"].as_str().unwrap().contains("did not pass"),
        "{seen:?}"
    );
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
async fn rp1_a_publication_report_records_passed_or_unknown_by_digest() {
    let run = Run::start().await;
    let bytes = b"retained output";
    let output = run.publish_file("output.txt", bytes).await;
    let check = |sha: String| json!({"kind":"publication","sha256":sha});
    let matching = run
        .report_of("match", check(digest(bytes)), "1", Some(&output))
        .await;
    let differing = run
        .report_of("differs", check("0".repeat(64)), "2", Some(&output))
        .await;
    let no_output = run.report_of("none", check(digest(bytes)), "3", None).await;
    for (report, verdict) in [
        (&matching, "passed"),
        (&differing, "unknown"),
        (&no_output, "unknown"),
    ] {
        let seen = run
            .observations(report["report"].as_str().unwrap(), 1)
            .await;
        assert_eq!(seen[0]["verdict"], verdict, "{seen:?}");
    }
}

#[tokio::test]
async fn rp1_a_replayed_report_key_records_no_second_observation() {
    let run = Run::start().await;
    let first = run.report("k", unsupported()).await;
    let id = first["report"].as_str().unwrap();
    let seen = run.observations(id, 1).await;
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert_eq!(seen[0]["verdict"], "unknown");
    let replay = run.report("k", unsupported()).await;
    assert_eq!(replay["report"], first["report"]);
    let other = run.report("other", unsupported()).await;
    run.observations(other["report"].as_str().unwrap(), 1).await;
    assert_eq!(run.observed(id).await.len(), 1);
}

#[tokio::test]
async fn rp2_a_report_replies_while_its_check_source_never_answers() {
    let run = Run::forged("hang").await;
    let started = Instant::now();
    let report = run.pr_report("k").await;
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "{:?}",
        started.elapsed()
    );
    assert!(
        run.observed(report["report"].as_str().unwrap())
            .await
            .is_empty()
    );
}

#[tokio::test]
async fn rp3_a_pad_pick_by_the_user_passes() {
    let run = Run::start().await;
    run.pad("notes").await;
    run.pick(&run.base.user, "notes").await;
    let report = run.report("k", pad_pick("notes")).await;
    let seen = run
        .observations(report["report"].as_str().unwrap(), 1)
        .await;
    assert_eq!(seen[0]["verdict"], "passed", "{seen:?}");
}

#[tokio::test]
async fn rp3_a_pad_pick_by_an_agent_or_a_message_or_none_stays_unknown() {
    let run = Run::start().await;
    run.pad("by-agent").await;
    run.pick(&run.spawner, "by-agent").await;
    run.pad("by-message").await;
    run.base
        .user
        .request(
            "message.send",
            json!({"to":run.job,"kind":"note","body":"picked B"}),
        )
        .await
        .unwrap();
    run.pad("by-no-one").await;
    for pad in ["by-agent", "by-message", "by-no-one", "gone"] {
        let report = run.report(pad, pad_pick(pad)).await;
        let seen = run
            .observations(report["report"].as_str().unwrap(), 1)
            .await;
        assert_eq!(seen[0]["verdict"], "unknown", "{pad}: {seen:?}");
        assert!(
            seen[0]["cause"]
                .as_str()
                .unwrap()
                .contains(&format!("no pick by the user in {BLOCK}")),
            "{pad}: {seen:?}"
        );
    }
}

#[tokio::test]
async fn rp3_a_later_user_pick_passes_on_verify() {
    let run = Run::start().await;
    run.pad("notes").await;
    let report = run.report("k", pad_pick("notes")).await;
    let id = report["report"].as_str().unwrap();
    let seen = run.observations(id, 1).await;
    assert_eq!(seen[0]["verdict"], "unknown");
    run.pick(&run.base.user, "notes").await;
    let verified = run
        .base
        .user
        .request("message.verifyResult", json!({"id":run.job,"report":id}))
        .await
        .unwrap();
    assert_eq!(verified["verdict"], "passed");
}

#[tokio::test]
async fn rp4_an_unknown_check_still_ends_the_job_as_a_report() {
    let run = Run::start().await;
    assert!(run.unreported().await);
    let report = run.report("k", pad_pick("gone")).await;
    let seen = run
        .observations(report["report"].as_str().unwrap(), 1)
        .await;
    assert_eq!(seen[0]["verdict"], "unknown");
    assert!(!run.unreported().await);
    assert_eq!(run.kept_by_a_day().await, Vec::<Value>::new());
}

#[tokio::test]
async fn rp4_a_hanging_check_still_ends_the_job() {
    let run = Run::forged("hang").await;
    assert!(run.unreported().await);
    let report = run.pr_report("k").await;
    assert!(
        run.observed(report["report"].as_str().unwrap())
            .await
            .is_empty()
    );
    assert!(!run.unreported().await);
    assert_eq!(run.kept_by_a_day().await, Vec::<Value>::new());
}
