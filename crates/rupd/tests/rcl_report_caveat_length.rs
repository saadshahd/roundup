use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const BOUND: Duration = Duration::from_secs(40);

const REPORTER: &str = r#"
import json,os,socket,sys,time
s=socket.socket(socket.AF_UNIX);s.settimeout(10);s.connect(sys.argv[1]);f=s.makefile('rb')
def call(id,method,p):
 s.sendall((json.dumps({'jsonrpc':'2.0','id':id,'method':method,'params':p})+'\n').encode());return json.loads(f.readline())
agent=os.environ['ROUNDUP_AGENT']
call(1,'daemon.identify',{'actor':{'kind':'agent','id':agent,'parent':None}})
call(8,'agent.signal',{'id':agent,'attempt':'1','payload':{'hook_event_name':'SessionStart','session_id':'00000000-0000-4000-8000-000000000006','source':'startup'}})
latest=None
noted.wait(30)
for n in range(400):
 r=call(2,'agent.instructions',{'id':agent})
 ds=r.get('result',{}).get('deliveries',[])
 if ds and ds[0]['state']=='submitted':
  latest=ds[0];break
 if ds:call(9,'agent.signal',{'id':agent,'attempt':ds[0]['attempt'],'payload':{'hook_event_name':'UserPromptSubmit','prompt':'Do it.'}})
 time.sleep(0.05)
for n,size in enumerate((1025,1024)):
 req={'id':agent,'key':'k','delivery':latest['id'],'result':'done','next':'','state':'reported','target':{'id':'t','revision':'1'},'check':{'kind':'unsupported','source':'none'},'caveats':['c'*size]}
 for t in range(200):
  r=call(3+n,'message.report',req)
  if r.get('error',{}).get('code')!=-32002:break
  time.sleep(0.05)
 o=socket.socket(socket.AF_UNIX);o.connect(sys.argv[2]);o.sendall(json.dumps(r).encode());o.close()
time.sleep(30)
"#;

struct Run {
    client: Client,
    _dir: tempfile::TempDir,
    job: String,
    reports: UnixListener,
    _server: tokio::task::JoinHandle<()>,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        let fake = project.join("fake-claude");
        let socket = project.join("rupd.sock");
        let reports = UnixListener::bind(project.join("reports.sock")).unwrap();
        let script = format!(
            "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nif [ \"$1\" = -p ]; then exit 1; fi\nexec python3 \"$(dirname \"$0\")/reporter.py\" '{}' \"$(dirname \"$0\")/reports.sock\" \"$@\"\n",
            socket.display()
        );
        std::fs::write(
            project.join("reporter.py"),
            [include_str!("support/fake_inbox.py"), REPORTER].concat(),
        )
        .unwrap();
        std::fs::write(&fake, script).unwrap();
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
        let served = Arc::clone(&daemon);
        let server = tokio::spawn(async move {
            let _ = rupd::serve(listener, served, watchers).await;
        });
        let client = Client::connect(&socket).await.unwrap();
        let door = client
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
        Self {
            client,
            _dir: dir,
            reports,
            job: node["id"].as_str().unwrap().to_owned(),
            _server: server,
        }
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    async fn answer(&self) -> Value {
        let (stream, _) = self.reports.accept().await.unwrap();
        let mut stream = stream.into_std().unwrap();
        stream.set_nonblocking(false).unwrap();
        let text = tokio::task::spawn_blocking(move || {
            let mut text = String::new();
            std::io::Read::read_to_string(&mut stream, &mut text).unwrap();
            text
        })
        .await
        .unwrap();
        serde_json::from_str(&text).unwrap()
    }

    async fn stored(&self) -> Value {
        self.client
            .request("message.progress", json!({"id":self.job}))
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn rcl1_a_caveat_of_1024_bytes_is_recorded_and_1025_is_refused() {
    let run = Run::start().await;
    tokio::time::timeout(BOUND, async {
        let refused = run.answer().await;
        assert_eq!(refused["error"]["code"], rpc::code::INVALID_PARAMS);
        assert_eq!(
            refused["error"]["message"],
            "invalid params: caveats[0] must be at most 1024 bytes"
        );
        let recorded = run.answer().await;
        assert!(recorded.get("error").is_none(), "{recorded}");
        let stored = run.stored().await.to_string();
        assert_eq!(stored.matches(&"c".repeat(1025)).count(), 0);
        assert!(stored.contains(&"c".repeat(1024)), "{stored}");
    })
    .await
    .unwrap();
}

#[test]
fn rcl2_a_refused_report_field_names_its_path_and_bound() {
    let report = |key: &str, caveats: &[usize]| {
        json!({
            "id": "1", "key": key, "delivery": "d",
            "target": {"id": "t", "revision": "1"},
            "result": "done", "next": "", "state": "reported",
            "check": {"kind": "unsupported", "source": "none"},
            "caveats": caveats.iter().map(|n| "c".repeat(*n)).collect::<Vec<_>>(),
        })
    };
    let said = |params| {
        rpc::params::<contracts::message::ReportParams>(params)
            .unwrap_err()
            .message
    };
    assert_eq!(
        said(report(&"k".repeat(257), &[])),
        "invalid params: key must be at most 256 bytes"
    );
    assert_eq!(
        said(report("k", &[10, 1025])),
        "invalid params: caveats[1] must be at most 1024 bytes"
    );
}
