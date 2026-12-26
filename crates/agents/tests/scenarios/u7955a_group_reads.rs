use std::path::{Path, PathBuf};

use rpc::code;
use serde_json::{Value, json};

use crate::common::Fixture;
use crate::u7853a_group_read::{git, key, shared_checkout, write, wrote};

async fn writes() -> (Fixture, String, Vec<(Value, PathBuf)>, impl Sized) {
    let (f, id, project, origin) = shared_checkout().await;
    wrote(&f, &id, &write(&project, "seed.txt", "a\nchanged\n")).await;
    let linked = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(linked.path()).unwrap().join("wt");
    git(
        &project,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "own/linked",
            &dir.display().to_string(),
        ],
    );
    wrote(&f, &id, &write(&dir, "lin.rs", "fn lin() {}\n")).await;
    let owned = f
        .call("agent.ownedChanges", json!({"id": id}))
        .await
        .unwrap();
    let groups = owned["groups"].as_array().unwrap();
    let sites = groups
        .iter()
        .map(|g| {
            let top = if g["branch"] == "main" {
                &project
            } else {
                &dir
            };
            (key(g), top.clone())
        })
        .collect();
    (f, id, sites, (origin, linked))
}

fn with_group(id: &str, group: &Value, extra: Value) -> Value {
    let mut params = json!({"id": id, "group": group});
    for (name, value) in extra.as_object().unwrap() {
        params[name] = value.clone();
    }
    params
}

async fn proves(f: &Fixture, id: &str, method: &str, group: &Value, top: &Path) {
    let linked = top.ends_with("wt");
    let language = if linked { "rust" } else { "" };
    match method {
        "agent.callPaths" => {
            let r = f
                .call(method, with_group(id, group, json!({})))
                .await
                .unwrap();
            let rows = r["languages"].as_array().cloned().unwrap_or_default();
            assert_eq!(
                rows.iter().any(|row| row["language"] == language),
                linked,
                "{r}"
            );
        }
        "agent.repeatScan" => {
            f.call(method, with_group(id, group, json!({})))
                .await
                .unwrap();
        }
        other => unreachable!("{other}"),
    }
}

async fn reads_the_checkout(method: &str) {
    let (f, id, sites, _keep) = writes().await;
    assert_eq!(sites.len(), 2);
    for (group, top) in &sites {
        proves(&f, &id, method, group, top).await;
    }
}

async fn refuses_a_group(method: &str) {
    let (f, id, sites, _keep) = writes().await;
    let params = json!({});
    let mut nowhere = sites[0].0.clone();
    nowhere["checkout"] = json!("/nowhere/wt");
    let mut elsewhere = sites[0].0.clone();
    elsewhere["repo"] = json!("/tmp");
    elsewhere["checkout"] = json!("/tmp");
    for group in [nowhere, elsewhere] {
        let err = f
            .call(method, with_group(&id, &group, params.clone()))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.starts_with("unsafe_path: "), "{}", err.message);
    }
}

macro_rules! method {
    ($reads:ident, $refuses:ident, $name:literal) => {
        #[tokio::test]
        async fn $reads() {
            reads_the_checkout($name).await;
        }
        #[tokio::test]
        async fn $refuses() {
            refuses_a_group($name).await;
        }
    };
}

method!(
    u7955a_call_paths_reads_the_checkout_the_groups_writes_sit_in,
    u7955a_call_paths_refuses_a_group_the_writes_do_not_name,
    "agent.callPaths"
);
method!(
    u7955a_repeat_scan_reads_the_checkout_the_groups_writes_sit_in,
    u7955a_repeat_scan_refuses_a_group_the_writes_do_not_name,
    "agent.repeatScan"
);

#[tokio::test]
async fn u7955a_tree_and_branch_read_as_before_and_without_a_group_an_agent_without_a_worktree_fails()
 {
    let (f, id, sites, _keep) = writes().await;
    for method in ["agent.callPaths", "agent.repeatScan"] {
        let err = f.call(method, json!({"id": id})).await.unwrap_err();
        assert_eq!(err.code, code::NOT_FOUND, "{method}");
        assert!(err.message.starts_with("no_worktree"), "{}", err.message);
    }
    let err = f
        .call(
            "agent.callPaths",
            with_group(&id, &sites[0].0, json!({"to": "branch"})),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.starts_with("group_target: "), "{}", err.message);
}
