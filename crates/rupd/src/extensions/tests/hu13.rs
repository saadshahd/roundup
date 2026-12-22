//! HU13: `$.ci.start` is for an Extension granted `ci`, and a public repo is refused.

use std::time::Duration;

use contracts::extension::{ApproveParams, Capability, SetOnParams};
use rpc::code;
use serde_json::{Value, json};

use super::{Fx, extensions, with};

const HUM: &str = r#"export function register(on) {
  on("action", { name: "user.hum", label: "Hum" }, async () => ({}));
}
"#;

pub(super) fn hum(root: &std::path::Path) {
    let dir = extensions(root).join("hum");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name": "hum", "module": "index.mjs", "permissions": [], "uses": ["service", "todos.own", "ci"], "settings": [{"name": "noteToCiAgent", "label": "Note to a running CI Agent", "type": "bool", "default": false}]});
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), HUM).unwrap();
}

fn manifest(granted: Vec<Capability>) -> super::super::manifest::Manifest {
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

impl Fx {
    pub(super) async fn hum_may_start_ci(&self) {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let loading = loop {
            let on = SetOnParams {
                dir: "hum".into(),
                on: true,
            };
            match self.daemon.extensions.set_on(&on) {
                Ok(loading) => break loading,
                Err(_) => {
                    tick.tick().await;
                }
            }
        };
        loading.await.unwrap();
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let mut user = self.user().await;
        while user.call("action.userList", Value::Null).await["result"]
            .as_array()
            .is_some_and(Vec::is_empty)
        {
            tick.tick().await;
        }
        let approve = ApproveParams {
            dir: "hum".into(),
            name: "hum".into(),
            uses: vec![Capability::Service, Capability::TodosOwn, Capability::Ci],
        };
        for _ in 0..200 {
            if self.daemon.extensions.approve(approve.clone()).is_ok() {
                break;
            }
            tick.tick().await;
        }
        for _ in 0..200 {
            if self.daemon.extensions.may_own_todos("ext:hum")
                && self.daemon.extensions.is_live("ext:hum")
            {
                return;
            }
            tick.tick().await;
        }
        panic!("hum never ran with its grants");
    }
}

#[tokio::test]
async fn hu13_an_extension_not_granted_ci_cannot_start_a_run() {
    let fx = with(hum).await;
    let granted = manifest(vec![Capability::TodosOwn]);
    for function in ["start", "stop"] {
        let err = fx
            .daemon
            .extensions
            .call(
                &fx.daemon,
                &granted,
                &format!("ci.{function}"),
                json!({"todo": 1, "step": "s", "branch": "b"}),
            )
            .await
            .unwrap_err();
        assert_eq!(err.code, code::FORBIDDEN, "{function}");
    }
}

#[tokio::test]
async fn hu13_a_public_repo_is_refused_and_the_thread_says_why() {
    let bin = tempfile::tempdir().unwrap();
    let fake = crate::github::tests::fake_gh(
        bin.path(),
        "case \"$1 $2\" in 'repo view') echo '{\"visibility\":\"PUBLIC\"}';; esac; exit 0",
    );
    crate::github::tests::FAKE.with(|f| *f.borrow_mut() = Some(fake));
    let fx = with(hum).await;
    fx.hum_may_start_ci().await;
    let mut user = fx.user().await;
    let hum_actor = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    let id = user.call("todo.create", json!({"title": "t"})).await["result"]["id"].clone();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..100 {
        let assigned = user
            .call("todo.assign", json!({"id": id, "owner": hum_actor}))
            .await;
        if assigned["error"].is_null() {
            break;
        }
        tick.tick().await;
    }

    let err = fx
        .daemon
        .extensions
        .call(
            &fx.daemon,
            &manifest(vec![Capability::Ci]),
            "ci.start",
            json!({"todo": id, "step": "s", "branch": "b"}),
        )
        .await
        .unwrap_err();
    assert!(err.message.starts_with("public_repo"), "{err:?}");
    let argv = std::fs::read_to_string(bin.path().join("gh.argv")).unwrap();
    assert!(!argv.contains("workflow"), "{argv}");
    let thread = user
        .call("todo.comments", json!({"id": id}))
        .await
        .to_string();
    assert!(thread.contains("public"), "{thread}");
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

fn ci_payload(hold: &str) -> contracts::ci::CiPayload {
    contracts::ci::CiPayload {
        run_key: "k1".into(),
        hold: hold.into(),
        todo: contracts::ci::CiTodo {
            id: 7,
            title: "t".into(),
            body: String::new(),
            change: 1,
            comments: Vec::new(),
        },
        pads: Vec::new(),
        step: "build".into(),
        branch: "hum/todo-7".into(),
        extension: contracts::ci::CiExtension {
            dir: "hum".into(),
            name: String::new(),
            grants: Vec::new(),
        },
        settings: json!({}),
        retries: 0,
        answer: None,
        resume_of: None,
        base: None,
    }
}

/// A Daemon whose Project is a git clone of a bare origin, and whose `gh` is a fake; `hold` 5 has a
/// CI run with the first report `777` when `reported`.
fn ci_daemon(
    root: &std::path::Path,
    bin: &std::path::Path,
    reported: bool,
) -> (std::sync::Arc<crate::Daemon>, std::path::PathBuf) {
    let fake = crate::github::tests::fake_gh(bin, "exit 0");
    crate::github::tests::FAKE.with(|f| *f.borrow_mut() = Some(fake));
    let origin = root.join("origin.git");
    git(root, &["init", "--bare", "-q", "origin.git"]);
    let daemon = std::sync::Arc::new(crate::auto_tests::running_daemon(root));
    git(root, &["init", "-q", "."]);
    git(root, &["remote", "add", "origin", origin.to_str().unwrap()]);
    if reported {
        let sender = crate::github_send::Sender::open(
            &daemon.data_dir,
            daemon.project.clone(),
            crate::github::program(),
        )
        .unwrap();
        sender.owe_start(&ci_payload("5")).unwrap();
        rusqlite::Connection::open(daemon.data_dir.join("project.db"))
            .unwrap()
            .execute("UPDATE ci_run SET run_id = '777' WHERE run_key = 'k1'", [])
            .unwrap();
    }
    (daemon, origin)
}

async fn taken(daemon: &crate::Daemon) {
    let notice = todos::Notice {
        holder: contracts::Actor {
            kind: contracts::ActorKind::Ext,
            id: "ext:hum".into(),
            parent: None,
        },
        todo: 7,
        hold: 5,
        event: contracts::extension::TodoEvent::Taken,
        answer: None,
        ready: None,
    };
    daemon.extensions.tell(daemon, notice).await;
}

fn stop_ref(origin: &std::path::Path) -> bool {
    std::process::Command::new("git")
        .arg("--git-dir")
        .arg(origin)
        .args(["rev-parse", "--verify", "-q", "refs/roundup/stop/5"])
        .output()
        .unwrap()
        .status
        .success()
}

#[tokio::test]
async fn hu40_a_taken_change_pushes_the_stop_ref_then_cancels_the_run() {
    let (root, bin) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (daemon, origin) = ci_daemon(root.path(), bin.path(), true);
    taken(&daemon).await;
    assert!(stop_ref(&origin));
    let argv = std::fs::read_to_string(bin.path().join("gh.argv")).unwrap();
    assert_eq!(argv.lines().last(), Some("run cancel 777"));
}

#[tokio::test]
async fn hu40_a_taken_change_with_no_ci_run_sends_nothing() {
    let (root, bin) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (daemon, origin) = ci_daemon(root.path(), bin.path(), false);
    taken(&daemon).await;
    assert!(!stop_ref(&origin));
    assert!(!bin.path().join("gh.argv").exists());
}
