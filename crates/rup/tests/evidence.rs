use crate::{daemon, evidence_support};
use evidence_support::Evidence;
use serde_json::{Value, json};

#[tokio::test]
async fn u3078b_delivery_report_and_verification_are_distinct() {
    let e = Evidence::start().await;
    let reported = e.progress().await;
    let r = &reported["results"][0];
    assert_eq!(r["report"], e.report);
    let instruction = e.instruction(&reported);
    assert_eq!(instruction["order"]["done"], "Login passes");
    assert_eq!(instruction["workstream"], e.home);
    assert_eq!(
        r["observations"],
        json!([{
            "verdict": "passed",
            "revision": "622e44dcf9a79b1243b22f75897645840444764efd9793a71e243458313d9ad4"
        }])
    );
    assert_eq!(reported["results"].as_array().unwrap().len(), 4);
}

#[tokio::test]
async fn u3078b_public_reports_cannot_forge_authority() {
    let e = Evidence::start().await;
    for refusal in e.bad.as_array().unwrap() {
        assert!(refusal["error"]["code"].is_number(), "{refusal}");
    }
    let before = e.progress().await;
    let pretender = e.project.client().await;
    pretender
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":e.report["author"]["id"],"parent":null}}),
        )
        .await
        .unwrap();
    assert_eq!(
        pretender
            .request("message.report", e.request.clone())
            .await
            .unwrap_err()
            .code,
        rpc::code::FORBIDDEN
    );
    assert_eq!(
        pretender
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"user","id":"you","parent":null}}),
            )
            .await
            .unwrap_err()
            .code,
        rpc::code::FORBIDDEN
    );
    assert_eq!(e.progress().await, before);
    assert_eq!(
        before["results"][0]["observations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn u3078a_reopen_retains_exact_progress_without_starting() {
    let mut e = Evidence::start().await;
    let moved = e
        .client
        .request("rail.createWorkstream", json!({"name":"Moved"}))
        .await
        .unwrap()["id"]
        .clone();
    e.client
        .request(
            "rail.move",
            json!({"id":e.report["author"]["id"],"parent":moved,"index":0}),
        )
        .await
        .unwrap();
    e.client
        .request("agent.stop", json!({"id":e.report["author"]["id"]}))
        .await
        .unwrap();
    let before = e.progress().await;
    assert_eq!(before["instructions"]["home"], moved);
    assert_eq!(e.instruction(&before)["workstream"], e.home);
    let launches = std::fs::read(e.logs.path().join("launches")).unwrap();
    let prompts = std::fs::read(e.logs.path().join("prompts")).unwrap();
    let messages = e.client.request("message.list", json!({})).await.unwrap();
    e.project.restart(&[
        (
            "FAKE_CLAUDE_LAUNCH_LOG",
            e.logs.path().join("launches").to_str().unwrap(),
        ),
        (
            "FAKE_CLAUDE_PROMPT_LOG",
            e.logs.path().join("prompts").to_str().unwrap(),
        ),
    ]);
    e.client = e.project.client().await;
    assert_eq!(e.progress().await, before);
    assert_eq!(
        e.client.request("message.list", json!({})).await.unwrap(),
        messages
    );
    assert_eq!(
        std::fs::read(e.logs.path().join("launches")).unwrap(),
        launches
    );
    assert_eq!(
        std::fs::read(e.logs.path().join("prompts")).unwrap(),
        prompts
    );
    assert_eq!(
        e.client
            .request("terminal.list", Value::Null)
            .await
            .unwrap(),
        json!([])
    );
}

#[tokio::test]
async fn u3078c_changed_revisions_and_unavailable_evidence_do_not_inherit_completion() {
    let e = Evidence::start().await;
    assert_eq!(e.progress().await["results"][0]["current"], true);
    let original = e.instruction(&e.progress().await)["order"].clone();
    for (field, value) in [
        ("ask", json!("Fix another path")),
        ("done", json!("New checks pass")),
        ("limits", json!(["New limits"])),
    ] {
        let mut changed = original.clone();
        changed[field] = value;
        e.client
            .request(
                "agent.setOrder",
                json!({"id":e.report["author"]["id"],"order":changed}),
            )
            .await
            .unwrap();
        let progress = e.progress().await;
        assert_eq!(progress["results"][0]["current"], false);
        assert_eq!(progress["results"][0]["report"], e.report);
    }
    e.client
        .request(
            "agent.setOrder",
            json!({"id":e.report["author"]["id"],"order":original}),
        )
        .await
        .unwrap();
    assert_eq!(e.progress().await["results"][0]["current"], false);
    std::fs::write(e.project.dir.path().join("output.txt"), "replacement bytes").unwrap();
    let progress = e.progress().await;
    let path = progress["results"][0]["availability"]["path"]
        .as_str()
        .unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"login output V1");
    e.client
        .request("deliverable.remove", e.report["request"]["output"].clone())
        .await
        .unwrap();
    let progress = e.progress().await;
    assert_eq!(
        progress["results"][0]["availability"]["kind"],
        "unavailable"
    );
    assert_eq!(progress["results"][0]["report"], e.report);
}

#[tokio::test]
async fn u3078c_message_replacements_make_a_result_historical() {
    let mut e = Evidence::start().await;
    let before = e.progress().await;
    assert_eq!(before["results"][0]["current"], true);
    let observed = before["results"][0]["observations"].clone();

    let order = e.instruction(&before)["order"].clone();
    let other = e
        .client
        .request(
            "agent.spawn",
            json!({
                "cwd": e.project.dir.path(), "parent": e.home, "name": "Unrelated",
                "order": order
            }),
        )
        .await
        .unwrap();
    daemon::next(&mut e.client, |event| match event {
        contracts::EventData::MessageDelivered(m) if m.body == "evidence-ready" => Some(()),
        _ => None,
    })
    .await;
    let other_query = json!({"project": e.project.dir.path(), "id": other["id"]});
    let unrelated = e
        .client
        .request("message.progress", other_query.clone())
        .await
        .unwrap();
    assert_eq!(unrelated["results"][0]["current"], true);

    let original = {
        let order = &order;
        let limits: String = order["limits"]
            .as_array()
            .unwrap()
            .iter()
            .map(|limit| format!("\n- {}", limit.as_str().unwrap()))
            .collect();
        format!(
            "{}\n\nDone when: {}\n\nLimits:{limits}",
            order["ask"].as_str().unwrap(),
            order["done"].as_str().unwrap()
        )
    };
    for body in [
        "Replace the implementation; done when the new checks pass",
        original.as_str(),
    ] {
        let message = e
            .client
            .request(
                "message.send",
                json!({
                    "to": e.report["author"]["id"], "kind": "note", "body": body
                }),
            )
            .await
            .unwrap();
        daemon::next(&mut e.client, |event| match event {
            contracts::EventData::MessageDelivered(m) if json!(m.id) == message["id"] => Some(()),
            _ => None,
        })
        .await;
        let progress = e.progress().await;
        assert_eq!(
            progress["instructions"]["current"],
            before["instructions"]["current"]
        );
        assert_eq!(
            progress["instructions"]["revisions"]
                .as_array()
                .unwrap()
                .last()
                .unwrap()["message"],
            message["id"]
        );
        let result = &progress["results"][0];
        assert_eq!(result["current"], false);
        assert_eq!(result["report"], e.report);
        assert_eq!(result["observations"], observed);
        assert_eq!(
            e.client
                .request("message.progress", other_query.clone())
                .await
                .unwrap(),
            unrelated
        );
    }
}

#[tokio::test]
async fn u3078h_unknown_external_effects_stay_unknown() {
    let e = Evidence::start().await;
    let calls = std::fs::read(e.logs.path().join("report.effects")).unwrap();
    assert_eq!(calls, b"deployment\npayment\npush\n");
    let prompts = std::fs::read(e.logs.path().join("prompts")).unwrap();
    let messages = e.client.request("message.list", json!({})).await.unwrap();
    let progress = e.progress().await;
    assert_eq!(
        std::fs::read(e.logs.path().join("report.effects")).unwrap(),
        calls
    );
    assert_eq!(
        std::fs::read(e.logs.path().join("prompts")).unwrap(),
        prompts
    );
    assert_eq!(
        e.client.request("message.list", json!({})).await.unwrap(),
        messages
    );
    for r in &progress["results"].as_array().unwrap()[1..] {
        assert_eq!(r["report"]["request"]["state"], "unknown-effect");
        let observations = r["observations"].as_array().unwrap();
        assert_eq!(observations.len(), 1);
        assert_eq!(observations[0]["verdict"], "unknown");
        let cause = observations[0]["cause"].as_str().unwrap();
        assert!(cause.contains("unsupported"), "{cause}");
        assert!(!observations[0]["action"].as_str().unwrap().is_empty());
    }
}

#[tokio::test]
async fn u3078c_only_the_latest_version_of_a_target_is_current() {
    let e = Evidence::with("replace").await;
    let progress = e.progress().await;
    let results = progress["results"].as_array().unwrap();
    assert_eq!(results[0]["current"], false);
    assert_eq!(results[4]["current"], true);
    assert_eq!(results[5]["current"], false);
    assert_eq!(results[6]["current"], true);
    assert_ne!(
        results[6]["report"]["publication"]["id"],
        e.report["publication"]["id"]
    );
    assert_eq!(
        results[6]["report"]["publication"]["target"]["sha256"],
        e.report["publication"]["target"]["sha256"]
    );
    assert_eq!(results[6]["observations"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn u3078b_wrong_version_source_cannot_verify_a_report() {
    let e = Evidence::with("wrong-digest").await;
    let observed = &e.progress().await["results"][0]["observations"][0];
    assert_eq!(observed["verdict"], "unknown");
    assert!(observed["cause"].as_str().unwrap().contains("digest"));
    assert!(!observed["action"].as_str().unwrap().is_empty());
}

#[tokio::test]
async fn rn10730a_an_earlier_attempt_may_report_its_current_work_order() {
    let mut e = Evidence::start().await;
    let script = r#"
import json,os,socket,sys,time
p=json.load(open(sys.argv[1]))['request'];s=socket.socket(socket.AF_UNIX);s.settimeout(10);s.connect(os.environ['RUPD_SOCKET']);f=s.makefile('rb')
def call(id,method,p):
 s.sendall((json.dumps({'jsonrpc':'2.0','id':id,'method':method,'params':p})+'\n').encode());return json.loads(f.readline())
call(1,'daemon.identify',{'actor':{'kind':'agent','id':os.environ['ROUNDUP_AGENT'],'parent':None}})
# The Daemon knows this process as the Agent's once it drains the SessionStart hook (A8473b): retry until then.
for n in range(200):
 r=call(2,'message.report',p)
 if r.get('error',{}).get('code')!=-32002:break
 time.sleep(0.05)
open(sys.argv[2],'w').write(json.dumps(r))
call(3,'message.send',{'to':'you','kind':'note','body':'old-attempt-refused'})
"#;
    let child = json!([
        "python3",
        "-c",
        script,
        e.logs.path().join("report"),
        e.logs.path().join("old-attempt")
    ])
    .to_string();
    e.client
        .request("agent.stop", json!({"id":e.report["author"]["id"]}))
        .await
        .unwrap();
    e.project.restart(&[
        ("FAKE_CLAUDE_CHILD_PROCESS", &child),
        (
            "FAKE_CLAUDE_LAUNCH_LOG",
            e.logs.path().join("launches").to_str().unwrap(),
        ),
    ]);
    e.client = e.project.subscribed().await;
    let resumed = e
        .client
        .request("agent.resume", json!({"id":e.report["author"]["id"]}))
        .await
        .unwrap();
    assert_ne!(resumed["attempt"], e.report["attempt"]);
    daemon::next(&mut e.client, |event| match event {
        contracts::EventData::MessageDelivered(m) if m.body == "old-attempt-refused" => Some(()),
        _ => None,
    })
    .await;
    let reply: Value =
        serde_json::from_slice(&std::fs::read(e.logs.path().join("old-attempt")).unwrap()).unwrap();
    assert!(reply["error"].is_null(), "{reply}");
    assert_eq!(reply["result"]["attempt"], e.report["attempt"], "{reply}");
    assert_eq!(
        reply["result"]["request"]["delivery"], e.report["request"]["delivery"],
        "{reply}"
    );
}

#[tokio::test]
async fn scl9919b_a_resumed_job_files_its_report() {
    let mut e = Evidence::start().await;
    let agent = e.report["author"]["id"].clone();
    let script = r#"
import json,os,socket,sys,time
s=socket.socket(socket.AF_UNIX);s.settimeout(10);s.connect(os.environ['RUPD_SOCKET']);f=s.makefile('rb')
def call(id,method,p):
 s.sendall((json.dumps({'jsonrpc':'2.0','id':id,'method':method,'params':p})+'\n').encode());return json.loads(f.readline())
agent=os.environ['ROUNDUP_AGENT']
call(1,'daemon.identify',{'actor':{'kind':'agent','id':agent,'parent':None}})
project=sys.argv[1]
latest=None
for n in range(400):
 r=call(2,'agent.instructions',{'project':project,'id':agent})
 ds=[d for d in r.get('result',{}).get('deliveries',[]) if d['attempt']!='1']
 if ds and ds[-1]['state']=='submitted':
  latest=ds[-1];break
 last=r
 time.sleep(0.05)
if latest is None:
 open(sys.argv[2],'w').write(json.dumps(last))
else:
 req={'project':project,'id':agent,'key':'report-'+latest['id'],'delivery':latest['id'],'result':'done','next':'','state':'reported','target':{'id':'t','revision':'1'},'check':{'kind':'unsupported','source':'resumed'}}
 r=call(3,'message.report',req)
 open(sys.argv[2],'w').write(json.dumps(r))
call(4,'message.send',{'to':'you','kind':'note','body':'resumed-report-filed'})
"#;
    let child = json!([
        "python3",
        "-c",
        script,
        e.project.dir.path(),
        e.logs.path().join("resumed-report")
    ])
    .to_string();
    e.client
        .request("agent.stop", json!({"id": agent}))
        .await
        .unwrap();
    e.project.restart(&[
        ("FAKE_CLAUDE_NO_TRANSCRIPT", "1"),
        ("FAKE_CLAUDE_CHILD_PROCESS", &child),
        (
            "FAKE_CLAUDE_LAUNCH_LOG",
            e.logs.path().join("launches").to_str().unwrap(),
        ),
        (
            "FAKE_CLAUDE_PROMPT_LOG",
            e.logs.path().join("prompts").to_str().unwrap(),
        ),
    ]);
    e.client = e.project.subscribed().await;
    let resumed = e
        .client
        .request("agent.resume", json!({"id": agent}))
        .await
        .unwrap();
    assert_ne!(resumed["attempt"], e.report["attempt"]);
    let order = json!({"kind":"work","ask":"Fix login again","done":"Login passes","limits":[]});
    e.client
        .request("agent.setOrder", json!({"id": agent, "order": order}))
        .await
        .unwrap();
    daemon::next(&mut e.client, |event| match event {
        contracts::EventData::MessageDelivered(m) if m.body == "resumed-report-filed" => Some(()),
        _ => None,
    })
    .await;
    let reply: Value =
        serde_json::from_slice(&std::fs::read(e.logs.path().join("resumed-report")).unwrap())
            .unwrap();
    assert!(reply.get("error").is_none(), "{reply}");
    assert_eq!(reply["result"]["attempt"], resumed["attempt"], "{reply}");
    let results = e.progress().await["results"].clone();
    let last = results.as_array().unwrap().last().unwrap();
    assert_eq!(last["report"]["attempt"], resumed["attempt"], "{last}");
}

#[tokio::test]
async fn u3078c_a_late_report_cannot_borrow_the_current_instruction_revision() {
    let e = Evidence::with("late-report").await;
    let progress = e.progress().await;
    assert_ne!(
        progress["instructions"]["current"],
        e.report["instruction_revision"]
    );
    assert_eq!(progress["results"][0]["current"], false);
    assert_eq!(e.report["order_revision"], e.report["instruction_revision"]);
}

#[tokio::test]
async fn u3078h_later_claims_cannot_supersede_unresolved_effects() {
    let e = Evidence::with("effect-claim").await;
    let progress = e.progress().await;
    for effect in e.effects.as_array().unwrap() {
        let rows = progress["results"].as_array().unwrap();
        let original = rows
            .iter()
            .find(|r| r["report"]["report"] == effect["report"])
            .unwrap();
        assert_eq!(original["current"], true);
        let claim = rows
            .iter()
            .find(|r| {
                r["report"]["request"]["key"]
                    == format!(
                        "{}-claim",
                        effect["request"]["target"]["id"].as_str().unwrap()
                    )
            })
            .unwrap();
        assert_eq!(claim["current"], false);
        let observed = &claim["observations"][0];
        assert_eq!(observed["verdict"], "unknown");
        assert!(
            observed["cause"]
                .as_str()
                .unwrap()
                .contains("external effect")
        );
    }
}

#[tokio::test]
async fn pd11239a_each_tool_runs_without_project_in_the_callers_project() {
    let e = Evidence::start().await;
    let id = e.report["request"]["id"].clone();
    let own = e.project.dir.path();
    let pad = e
        .client
        .request("pad.create", json!({"name": "pd11239a", "text": "kept\n"}))
        .await
        .unwrap();
    e.client
        .request(
            "pad.delete",
            json!({"name": "pd11239a", "operation": "pd11239a-delete", "expectedIncarnation": pad["incarnation"]}),
        )
        .await
        .unwrap();
    let calls = [
        ("message.progress", json!({"id": id})),
        ("message.reconcileWork", json!({"id": id})),
        (
            "message.resumeWork",
            json!({"id": id, "request": "pd11239a-resume"}),
        ),
        ("deliverable.get", json!({"id": "absent"})),
        ("deliverable.move", json!({"id": "absent", "home": null})),
        ("deliverable.remove", json!({"id": "absent"})),
        ("deliverable.resolve", json!({"id": "absent"})),
        ("pad.restore", json!({"operation": "pd11239a-delete"})),
        (
            "pad.redoDelete",
            json!({"restoredOperation": "a", "operation": "b", "expectedIncarnation": "c", "expectedRevision": 0, "expectedHome": null}),
        ),
    ];
    for (method, params) in calls {
        let mut with = params.clone();
        with["project"] = json!(own);
        let bare = e.client.request(method, params).await;
        let keyed = e.client.request(method, with).await;
        let shown = |r: &Result<Value, rpc::RpcError>| match r {
            Ok(v) => format!("ok {v}"),
            Err(err) => format!("{} {}", err.code, err.message),
        };
        assert_eq!(shown(&bare), shown(&keyed), "{method}");
        if let Err(err) = &bare {
            assert!(
                !err.message.contains("project"),
                "{method}: {}",
                err.message
            );
        }
    }
}

#[tokio::test]
async fn pd11239b_a_report_with_only_its_own_fields_is_recorded() {
    let e = Evidence::start().await;
    let progress = e.progress().await;
    let recorded = &progress["results"][0]["report"];
    assert_eq!(*recorded, e.report);
    assert_eq!(recorded["author"]["id"], e.report["request"]["id"]);
}

#[tokio::test]
async fn pd11239c_a_worktree_folder_names_its_project() {
    let e = Evidence::start().await;
    for args in [
        &["init", "-q", "-b", "main"][..],
        &["config", "user.email", "pd@example.com"],
        &["config", "user.name", "PD"],
        &["add", "-A"],
        &["commit", "-qm", "PD11239c"],
    ] {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(e.project.dir.path())
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    }
    e.client
        .request("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let spawned = e
        .client
        .request(
            "agent.spawn",
            json!({"cwd": e.project.dir.path(), "parent": e.home, "name": "Folder"}),
        )
        .await
        .unwrap();
    let tree: Vec<contracts::agent::RailNode> =
        serde_json::from_value(e.client.request("rail.tree", Value::Null).await.unwrap()).unwrap();
    let folder = tree
        .into_iter()
        .find(|n| n.id == spawned["id"].as_str().unwrap())
        .unwrap()
        .worktree()
        .unwrap()
        .path;
    let mut q = e.query();
    q["project"] = json!(folder);
    let progress = e.client.request("message.progress", q).await.unwrap();
    assert_eq!(progress["results"][0]["report"], e.report);
    let mut foreign = e.query();
    foreign["project"] = json!("/not/a/worktree/of/this/project");
    let refusal = e
        .client
        .request("message.progress", foreign)
        .await
        .unwrap_err();
    assert!(
        refusal.message.contains("belongs to another Project"),
        "{}",
        refusal.message
    );
}
