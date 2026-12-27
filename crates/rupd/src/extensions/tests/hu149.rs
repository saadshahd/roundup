use contracts::extension::{Capability, PrReport, PrStanding, ToExtension};
use serde_json::{Value, json};

use crate::Daemon;
use crate::auto_tests::running_daemon;
use crate::dcl5_tests::call;

const AT: &str = "2026-12-27T10:00:00Z";

fn hum() -> super::super::manifest::Manifest {
    let granted = vec![Capability::TodosOwn];
    super::super::manifest::Manifest {
        name: "hum".into(),
        module: "index.mjs".into(),
        permissions: Vec::new(),
        uses: granted.clone(),
        dir: "hum".into(),
        granted,
        settings: Vec::new(),
        app_wide: false,
        description: None,
        commands: Vec::new(),
        version: None,
        value: None,
    }
}

fn report(state: PrStanding, merged_at: Option<&str>) -> PrReport {
    PrReport {
        number: 7,
        head: "h1".into(),
        state,
        approved: true,
        passed: vec!["a".into()],
        failed: Vec::new(),
        running: Vec::new(),
        changes: Vec::new(),
        merged_at: merged_at.map(str::to_owned),
    }
}

fn down(daemon: &Daemon) {
    daemon
        .extensions
        .remember("hum", "print".into(), Some(&hum()));
}

async fn owned(daemon: &Daemon, extra: Value) -> u32 {
    let mut params = json!({"title": "t", "pr": 7});
    params
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let id = call(daemon, "todo.create", params).await["id"]
        .as_u64()
        .unwrap();
    let owner = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    call(daemon, "todo.assign", json!({"id": id, "owner": owner})).await;
    u32::try_from(id).unwrap()
}

fn pr_frames(daemon: &Daemon) -> Vec<PrReport> {
    daemon
        .extensions
        .unheard
        .lock()
        .iter()
        .filter_map(|(_, frame)| match frame {
            ToExtension::Todo { pr: Some(pr), .. } => Some(pr.clone()),
            _ => None,
        })
        .collect()
}

async fn finished(daemon: &Daemon, id: u32) -> bool {
    call(daemon, "todo.get", json!({"id": id})).await["done"] == true
}

#[tokio::test]
async fn hu149_the_frame_waits_for_a_down_extension() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = running_daemon(dir.path());
    down(&daemon);
    let id = owned(&daemon, json!({})).await;
    daemon
        .hear_pr(id, report(PrStanding::Merged, Some(AT)))
        .await;
    let frames = pr_frames(&daemon);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].state, PrStanding::Merged);
    assert_eq!(frames[0].merged_at.as_deref(), Some(AT));
    assert!(
        daemon
            .extensions
            .unheard
            .lock()
            .iter()
            .all(|(to, _)| to == "ext:hum")
    );
}

#[tokio::test]
async fn hu149_a_merge_completes_the_todo_with_no_app_and_no_extension() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = running_daemon(dir.path());
    down(&daemon);
    let id = owned(&daemon, json!({})).await;
    assert!(!finished(&daemon, id).await);
    daemon
        .hear_pr(id, report(PrStanding::Merged, Some(AT)))
        .await;
    assert!(finished(&daemon, id).await);
}

#[tokio::test]
async fn hu149_pr_closes_false_leaves_it_open() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = running_daemon(dir.path());
    down(&daemon);
    let id = owned(&daemon, json!({"pr_closes": false})).await;
    daemon
        .hear_pr(id, report(PrStanding::Merged, Some(AT)))
        .await;
    assert!(!finished(&daemon, id).await);
}

#[tokio::test]
async fn hu149_a_restart_of_both_loses_no_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    let ext = dir.path().join("extensions");
    let daemon = running_daemon(&root).with_extensions(&ext);
    down(&daemon);
    let id = owned(&daemon, json!({})).await;
    daemon.hear_pr(id, report(PrStanding::Closed, None)).await;
    assert_eq!(pr_frames(&daemon).len(), 1);
    drop(daemon);
    let restarted = super::super::Host::new(ext);
    let kept = restarted.unheard.lock();
    assert_eq!(kept.len(), 1);
    assert!(matches!(
        &kept[0],
        (to, ToExtension::Todo { id: got, pr: Some(pr), .. })
            if to == "ext:hum" && *got == id && pr.state == PrStanding::Closed
    ));
}

#[tokio::test]
async fn hu149_a_start_sends_current_states_and_untaken_ends() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = running_daemon(dir.path());
    down(&daemon);
    let id = owned(&daemon, json!({})).await;
    let mine = daemon.todos.open_pr_todos_of("ext:hum");
    assert_eq!(mine, [id]);
    assert!(daemon.todos.open_pr_todos_of("ext:other").is_empty());
    daemon.pr_watches.watching_todo(7);
    daemon.pr_watches.unhear(&mine);
    daemon.hear_pr(id, report(PrStanding::Closed, None)).await;
    let waiting = pr_frames(&daemon);
    assert_eq!(waiting.len(), 1);
    assert_eq!(waiting[0].state, PrStanding::Closed);
}

#[tokio::test]
async fn hu149_the_manual_check_sends_the_watchs_merged_frame() {
    let pull = r#"{"number":7,"state":"closed","draft":false,"html_url":"u","head":{"ref":"b","sha":"abc"},"base":{"ref":"main","sha":"m"},"mergeable_state":"clean","merged_at":"2026-12-27T10:00:00Z"}"#;
    let reviews = r#"[{"user":{"login":"u"},"state":"APPROVED","html_url":"r","commit_id":"abc"}]"#;
    let runs = r#"{"check_runs":[{"id":1,"name":"a","status":"completed","conclusion":"success","html_url":"c"}]}"#;
    let rules = r#"[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"a"}]}}]"#;
    let script = format!(
        "case \"$*\" in\n\
             'pr view'*) echo '{view}';;\n\
             *reviews*) printf 'HTTP/2.0 200 OK\\r\\n\\r\\n%s' '{reviews}';;\n\
             */pulls/*) printf 'HTTP/2.0 200 OK\\r\\n\\r\\n%s' '{pull}';;\n\
             *check-runs*) printf 'HTTP/2.0 200 OK\\r\\n\\r\\n%s' '{runs}';;\n\
             */status) printf 'HTTP/2.0 200 OK\\r\\n\\r\\n%s' '{{\"statuses\":[]}}';;\n\
             */rules/*) printf 'HTTP/2.0 200 OK\\r\\n\\r\\n%s' '{rules}';;\n\
             esac",
        view = r#"{"number":7,"url":"u","title":"T","body":"","state":"MERGED","isDraft":false,"autoMergeRequest":null,"headRefOid":"abc","mergedAt":"2026-12-27T10:00:00Z"}"#,
    );
    let bin = tempfile::tempdir().unwrap();
    let fake = crate::github::tests::fake_gh(bin.path(), &script);
    crate::github::tests::FAKE.with(|f| *f.borrow_mut() = Some(fake));
    let dir = tempfile::tempdir().unwrap();
    let daemon = running_daemon(dir.path());
    down(&daemon);
    let id = owned(&daemon, json!({})).await;
    call(&daemon, "todo.checkPr", json!({"id": id})).await;
    let frames = pr_frames(&daemon);
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].state, PrStanding::Merged);
    assert!(frames[0].approved);
    assert_eq!(frames[0].head, "abc");
    assert_eq!(frames[0].passed, ["a"]);
    assert_eq!(frames[0].merged_at.as_deref(), Some(AT));
    daemon
        .hear_pr(id, report(PrStanding::Merged, Some(AT)))
        .await;
    assert_eq!(pr_frames(&daemon).len(), 1);
}
