use std::time::Duration;

use contracts::agent::RailNode;
use contracts::pad::Pad;
use contracts::todo::Todo;
use contracts::{Actor, ActorKind, EventData};
use serde_json::json;

use super::contexts::Shim;
use super::daemon::{self, Project, start};
use super::{HOLD_PLAIN, REDUCE, actor, client_as, seen_at, start_door};

#[tokio::test]
async fn b24_a_door_reads_its_brief_then_creates_and_updates_a_todo_over_mcp() {
    let project = daemon::start_real(
        "b24_a_door_reads_its_brief_then_creates_and_updates_a_todo_over_mcp",
        &[],
    );
    let mut client = project.subscribed().await;
    let workstream = client
        .request(
            "rail.createWorkstream",
            json!({"name": "workstream", "parent": null, "order":{"kind":"work","ask":"What is this Workstream for?","limits":[]}}),
        )
        .await
        .unwrap();
    let door = workstream["id"].as_str().unwrap().to_owned();
    client
        .request("rail.startDoor", json!({ "id": door }))
        .await
        .unwrap();

    let updated = project
        .next(&mut client, |data| match data {
            EventData::TodoUpdated(todo) if !todo.body.is_empty() => Some(todo),
            _ => None,
        })
        .await;
    let model = project.model.as_ref().unwrap();
    let result = model.tool_result("toolu_update_todo").await;
    assert!(
        result["content"]
            .as_str()
            .unwrap()
            .contains("owned files: none yet"),
        "{result}"
    );
    let journal = model.journal();
    let request = &journal
        .iter()
        .find(|entry| entry["body"]["tools"].is_array())
        .unwrap()["body"];
    let brief = request["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "system")
        .map(|m| m["content"].as_str().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(brief.contains("coordinating Door"), "{request}");
    assert!(
        !brief.contains(HOLD_PLAIN),
        "LC3: the Door's Brief omits the pinned hold:Plain body"
    );
    assert!(brief.contains(REDUCE), "Q6: the pinned reduce body");
    assert!(!brief.contains(&format!("Agent id is {door}")));
    assert_eq!(updated.title, "plan the workstream");
    assert_eq!(updated.body, "owned files: none yet");
    assert_eq!(
        updated.creator,
        Actor {
            kind: ActorKind::Agent,
            id: door,
            parent: None
        }
    );
    let stored: Vec<contracts::todo::TodoRow> = serde_json::from_value(
        project
            .client()
            .await
            .request("todo.list", json!(null))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].title, updated.title);
    let read: Todo = serde_json::from_value(
        project
            .client()
            .await
            .request("todo.get", json!({"id": stored[0].id}))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(read.body, updated.body);
}

async fn model_saw(project: &Project, needle: &str) {
    let model = project.model.as_ref().unwrap();
    let asked = || {
        model
            .journal()
            .iter()
            .map(|entry| entry["body"]["messages"].to_string())
            .collect::<Vec<_>>()
    };
    let seen = tokio::time::timeout(project.bound(), async {
        let mut tick = tokio::time::interval(Duration::from_millis(25));
        while !asked().iter().any(|body| body.contains(needle)) {
            tick.tick().await;
        }
    })
    .await;
    assert!(
        seen.is_ok(),
        "the model was never asked {needle:?}: {:#?}",
        asked().last()
    );
}

async fn door_with_children(project: &Project, consult: bool) -> (String, String, String) {
    let user = project.client().await;
    let door = start_door(&user).await;
    let as_door = client_as(project, actor(ActorKind::Agent, &door)).await;
    let spawn = |name: &str, role: &str, ask: &str| {
        json!({"name": name, "parent": door, "cwd": project.dir.path(), "role": role,
            "prompt": ask, "order": {"kind": "work", "ask": ask, "limits": []}})
    };
    let job = as_door
        .request("agent.spawn", spawn("open-job", "job", "Do the one thing."))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut ids = vec![job.clone()];
    let mut idle = String::new();
    if consult {
        idle = as_door
            .request(
                "agent.spawn",
                spawn("idle-consult", "consult", "Answer when asked."),
            )
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        ids.push(idle.clone());
    }
    daemon::poll_until("every child to finish a turn", async || {
        let tree = project.rail_tree(&user).await;
        ids.iter()
            .all(|id| {
                tree.iter()
                    .any(|n| n.id == *id && n.status().is_some_and(|s| s.finished != "0"))
            })
            .then_some(())
    })
    .await;
    (door, job, idle)
}

async fn deliver_stop_note(user: &::rpc::Client, door: &str) {
    let waiting = daemon::poll_until("the stop note for the open Job", async || {
        let list = user
            .request("message.list", json!({"to": door}))
            .await
            .ok()?;
        let note = list.as_array()?.iter().find(|m| {
            m["body"]
                .as_str()
                .is_some_and(|b| b.starts_with("[stopped]"))
        })?;
        Some(note["status"] == "pending")
    })
    .await;
    if waiting {
        user.request(
            "message.send",
            json!({"to": door, "kind": "note", "body": "Read the stop note."}),
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn dcl7_restart_resumes_only_jobs_selected_by_door() {
    let mut project = daemon::start_real("dcl7_restart_resumes_only_jobs_selected_by_door", &[]);
    let (door, job, consult) = door_with_children(&project, true).await;
    let reported = reported_job(&project, &door).await;
    deliver_stop_note(&project.client().await, &door).await;
    model_saw(&project, "[stopped]").await;
    begin_second_turn(&project, &job).await;
    let earlier_notes = start_notes(&project).len();
    let requests = quit_and_relaunch(&mut project).await;
    let user = project.client().await;
    let tree = project.rail_tree(&user).await;
    let node = |tree: &[RailNode], id: &str| tree.iter().find(|n| n.id == id).cloned().unwrap();
    let (job_before, consult_before) = (node(&tree, &job), node(&tree, &consult));
    let reported_before = node(&tree, &reported);
    assert!(
        [&door, &job, &consult]
            .into_iter()
            .all(|id| node(&tree, id).terminal_id().is_none())
    );
    assert_eq!(project.model.as_ref().unwrap().journal().len(), requests);

    start_door_again(&user, &door).await;
    let start_note = daemon::poll_until("the relaunched Door's start note", async || {
        let notes = start_notes(&project);
        (notes.len() > earlier_notes).then(|| notes.last().cloned().unwrap())
    })
    .await;
    model_saw(&project, &format!("- {job} open-job (attempt 1)")).await;
    resume_result(&project).await;
    daemon::poll_until("the resumed Job's new Attempt", async || {
        let tree = project.rail_tree(&user).await;
        (node(&tree, &job).attempt() != job_before.attempt()).then_some(())
    })
    .await;
    let tree = project.rail_tree(&user).await;
    let consult_after = node(&tree, &consult);
    assert_eq!(
        consult_after.attempt(),
        consult_before.attempt(),
        "an idle Consult stays stopped"
    );
    assert!(consult_after.terminal_id().is_none());
    let reported_after = node(&tree, &reported);
    assert_eq!(
        reported_after.attempt(),
        reported_before.attempt(),
        "a reported Job stays stopped"
    );
    assert!(reported_after.terminal_id().is_none());
    assert!(
        start_note.contains(&format!("- {job} ")),
        "the start note lists the cut-off Job: {start_note}"
    );
    assert!(
        !start_note.contains(&format!("- {reported} ")),
        "the start note names the reported Job: {start_note}"
    );
}

fn start_notes(project: &Project) -> Vec<String> {
    let journal = project.model.as_ref().unwrap().journal();
    journal
        .iter()
        .rev()
        .map(|entry| {
            let messages = entry["body"]["messages"].as_array().unwrap();
            messages
                .iter()
                .map(|message| message.to_string())
                .filter(|message| message.contains("[open jobs]"))
                .collect::<Vec<_>>()
        })
        .find(|notes| !notes.is_empty())
        .unwrap_or_default()
}

const JOB_REPORT: &str = r#"import hashlib,json,os,socket,time
id=os.environ['ROUNDUP_AGENT']
s=socket.socket(socket.AF_UNIX);s.settimeout(10);s.connect(os.environ['RUPD_SOCKET']);f=s.makefile('rb')
n=0
def call(method,p):
 global n
 n+=1;s.sendall((json.dumps({'jsonrpc':'2.0','id':n,'method':method,'params':p})+'\n').encode())
 while True:
  r=json.loads(f.readline())
  if r.get('id')==n:
   assert 'result' in r,r
   return r['result']
call('daemon.identify',{'actor':{'kind':'agent','id':id,'parent':None}})
end=time.monotonic()+10
while True:
 ins=call('agent.instructions',{'id':id})
 ds=[d for d in ins['deliveries'] if d['state']=='submitted']
 if ds:break
 assert time.monotonic()<end,'no submitted instruction'
 time.sleep(.05)
text=b'job output'
open(os.path.join(ins['project'],'output.txt'),'wb').write(text)
pub=call('deliverable.publish',{'key':'out','title':'Output','target':{'kind':'file','path':'output.txt'}})
call('message.report',{'project':ins['project'],'id':id,'key':'out','delivery':ds[-1]['id'],'target':{'id':'out','revision':'v1'},'output':{'project':pub['project'],'id':pub['id']},'result':'Done.','next':'','state':'reported','check':{'kind':'publication','sha256':hashlib.sha256(text).hexdigest()}})
"#;

async fn reported_job(project: &Project, door: &str) -> String {
    let as_door = client_as(project, actor(ActorKind::Agent, door)).await;
    std::fs::write(project.dir.path().join("report-job.py"), JOB_REPORT).unwrap();
    std::fs::write(
        project.dir.path().join(".claude/settings.json"),
        json!({"permissions": {"defaultMode": "default", "allow": ["Bash(python3 report-job.py)"]}})
            .to_string(),
    )
    .unwrap();
    let id = as_door
        .request(
            "agent.spawn",
            json!({"name": "reported-job", "parent": door, "cwd": project.dir.path(),
                "role": "job", "prompt": "Report the one thing.",
                "order": {"kind": "work", "ask": "Report the one thing.", "limits": []}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let report = project
        .model
        .as_ref()
        .unwrap()
        .tool_result("toolu_dcr4_report")
        .await;
    assert!(
        report["is_error"] != true,
        "the Job's report failed: {report}"
    );
    let user = project.client().await;
    daemon::poll_until("the reporting Job to finish its turn", async || {
        let tree = project.rail_tree(&user).await;
        tree.iter()
            .any(|n| {
                n.id == id
                    && n.status()
                        .as_ref()
                        .is_some_and(|s| s.kind == contracts::Kind::Idle)
            })
            .then_some(())
    })
    .await;
    id
}

async fn begin_second_turn(project: &Project, job: &str) {
    daemon::signal(
        &project.client().await,
        job,
        json!({"hook_event_name": "UserPromptSubmit"}),
    )
    .await;
}

async fn quit_and_relaunch(project: &mut Project) -> usize {
    let programs: Vec<u64> = project
        .client()
        .await
        .request("terminal.list", json!(null))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|terminal| terminal["program_pid"].as_u64())
        .collect();
    assert!(!programs.is_empty(), "the Agents' programs report a pid");
    let claude = daemon::aimock::routed_claude(project.dir.path());
    let home = project.dir.path().join("home");
    let url = project.model.as_ref().unwrap().url.clone();
    project.close().await;
    daemon::poll_until("every Agent program to exit", async || {
        let mut alive = false;
        for pid in &programs {
            alive |= std::process::Command::new("kill")
                .args(["-0", &pid.to_string()])
                .stderr(std::process::Stdio::null())
                .status()
                .unwrap()
                .success();
        }
        (!alive).then_some(())
    })
    .await;
    let requests = project.model.as_ref().unwrap().journal().len();
    project.restart(&[
        ("ROUNDUP_CLAUDE_BIN", claude.to_str().unwrap()),
        ("HOME", home.to_str().unwrap()),
        ("CLAUDE_CODE_OAUTH_TOKEN", ""),
        ("AIMOCK_URL", &url),
    ]);
    requests
}

async fn start_door_again(user: &::rpc::Client, door: &str) {
    user.request("rail.startDoor", json!({ "id": door }))
        .await
        .unwrap();
    user.request(
        "message.send",
        json!({"to": door, "kind": "note", "body": "Where do things stand?"}),
    )
    .await
    .unwrap();
}

async fn resume_result(project: &Project) {
    let result = project
        .model
        .as_ref()
        .unwrap()
        .tool_result("toolu_dcl7_resume")
        .await;
    assert!(result["is_error"] != true, "{result}");
}

#[tokio::test]
async fn m9_a_door_calls_make_and_start_a_workstream() {
    let project = start(&[]);
    let user = project.client().await;
    let door = start_door(&user).await;
    let mut shim = Shim::start(&project, &door).await;

    let order = json!({"kind": "work", "ask": "What is this Workstream for?", "limits": []});
    let made = shim
        .call(
            "rail_createWorkstream",
            json!({"name": "x", "parent": null, "order": order}),
        )
        .await;
    let made = made["id"].as_str().unwrap().to_owned();
    shim.call("rail_startDoor", json!({ "id": made })).await;

    let tree = project.rail_tree(&user).await;
    let node = tree.iter().find(|n| n.id == made).unwrap();
    assert_eq!(node.name, "x");
    assert!(node.parent.is_none());
    assert!(node.attempt().is_some(), "its Door is started");
    assert!(
        tree.iter().any(|n| n.id == door),
        "the Door that asked stays"
    );
}

#[tokio::test]
async fn dcl7_update_door_todo_and_pad_calls_change_the_records() {
    let project = start(&[]);
    let user = project.client().await;
    let mut ids = Vec::new();
    for title in ["untouched", "reconcile"] {
        let todo = user
            .request("todo.create", json!({ "title": title }))
            .await
            .unwrap();
        ids.push(todo["id"].clone());
    }
    user.request(
        "pad.create",
        json!({"name": "notes", "text": "before the update"}),
    )
    .await
    .unwrap();
    let door = start_door(&user).await;
    let mut shim = Shim::start(&project, &door).await;

    shim.call("todo_update", json!({"id": ids[1], "body": "job ended"}))
        .await;
    shim.call(
        "pad_write",
        json!({"name": "notes", "text": "after the update"}),
    )
    .await;

    for (id, body) in ids.iter().zip(["", "job ended"]) {
        let read: Todo =
            serde_json::from_value(user.request("todo.get", json!({"id": id})).await.unwrap())
                .unwrap();
        assert_eq!(read.body, body);
    }
    let pad: Pad = serde_json::from_value(
        user.request("pad.read", json!({"name": "notes"}))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(pad.text, "after the update");
}

#[tokio::test]
async fn b4699a_a_door_is_told_to_spawn_one_shaping_child_and_the_child_is_its_own() {
    let report = tempfile::tempdir().unwrap().keep().join("seen.json");
    let project = start(&[("FAKE_CLAUDE_BRIEF_REPORT", report.to_str().unwrap())]);
    let user = project.client().await;
    let door = start_door(&user).await;
    let brief = seen_at(&report).await.brief;
    assert!(
        brief.contains("spawn exactly one shaping child under yourself in this Workstream"),
        "the Door's delivered Brief carries the shaping rule: {brief}"
    );
    let mut shim = Shim::start(&project, &door).await;

    let child = shim
        .call(
            "agent_spawn",
            json!({"name": "shape", "role": "job", "cwd": project.dir.path(), "prompt": "shape it",
                "order": {"kind": "work", "ask": "Shape it.", "limits": []}}),
        )
        .await;

    let tree = project.rail_tree(&user).await;
    let node = tree.iter().find(|n| child["id"] == n.id.as_str()).unwrap();
    assert_eq!(node.parent.as_deref(), Some(door.as_str()));
}
