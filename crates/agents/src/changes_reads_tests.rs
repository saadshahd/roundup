use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::Duration;

use rpc::Bus;
use terminal::Terminals;

use crate::agent::Runs;
use crate::store::tests::{running_agent, shared_over_temp_dir};
use crate::{Agents, Launcher, Observation, worktree};

fn slow_git(
    seconds: &str,
    repo: &std::path::Path,
) -> (tempfile::TempDir, std::path::PathBuf, worktree::Git) {
    let real = String::from_utf8(
        rpc::busy::command("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    std::fs::write(repo.join("edited.rs"), "fn main() {}\n").unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "ae@example.com"],
        vec!["config", "user.name", "AE"],
        vec!["add", "."],
        vec!["commit", "-q", "-m", "AE"],
    ] {
        assert!(
            rpc::busy::command("git")
                .args(&args)
                .current_dir(repo)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::write(repo.join("edited.rs"), "fn main() { 1; }\n").unwrap();
    let tools = tempfile::tempdir().unwrap();
    let calls = tools.path().join("calls");
    let wrapper = tools.path().join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\necho \"$@\" >> {}\nsleep {seconds}\nexec {} \"$@\"\n",
            calls.display(),
            real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools.path());
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    (tools, calls, worktree::Git::with_path(path))
}

fn calls(path: &std::path::Path) -> usize {
    std::fs::read_to_string(path).map_or(0, |text| text.lines().count())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ln11662b_twenty_owned_changes_reads_share_two_reads_of_git() {
    let dir = tempfile::tempdir().unwrap();
    let (_tools, log, git) = slow_git("0.1", dir.path());
    let bus = Bus::new();
    let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
    let agents = Agents::open_in(
        dir.path(),
        dir.path(),
        bus,
        terminals,
        Launcher::new(
            "claude",
            dir.path().join("claude.json"),
            dir.path().join("rup"),
            None,
        ),
        git,
        crate::Quiet::default().shared(),
    )
    .unwrap();
    let id = running_agent(&agents.shared, None);
    agents
        .shared
        .runs()
        .agent_mut(&id)
        .unwrap()
        .facts
        .record(dir.path().join("edited.rs").display().to_string());

    let agents = Arc::new(agents);
    let mut reads = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let (agents, id) = (Arc::clone(&agents), id.clone());
        reads.spawn(async move { agents.owned_changes(&id).await });
    }
    while let Some(read) = reads.join_next().await {
        assert!(read.unwrap().is_ok());
    }

    let shared = calls(&log);
    assert!(shared > 0);
    let one_read = {
        agents.owned_changes(&id).await.unwrap();
        calls(&log) - shared
    };
    assert!(shared <= 4 * one_read, "{shared} calls");
}

#[tokio::test(flavor = "current_thread")]
async fn ln11662b_a_slow_git_does_not_hold_another_rpc() {
    let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (_tools, _log, git) = slow_git("1", dir.path());
    let shared = crate::store::tests::with_git(shared, git);
    let id = running_agent(&shared, None);
    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": dir.path().join("edited.rs")},
    });
    let signal = {
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let _ = shared
                .observe_in_lane(
                    contracts::Actor::daemon(),
                    &id,
                    "1",
                    Observation::Signal(payload),
                )
                .await;
        })
    };
    tokio::task::yield_now().await;

    tokio::time::sleep(Duration::from_millis(5)).await;

    assert!(!signal.is_finished());
    drop(dir);
    signal.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ln11662b_one_agents_signals_keep_their_order() {
    let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (_tools, _log, git) = slow_git("0.3", dir.path());
    let shared = crate::store::tests::with_git(shared, git);
    let id = running_agent(&shared, None);
    let bash = |event: &str| {
        serde_json::json!({
            "hook_event_name": event,
            "tool_name": "Bash",
            "tool_input": {"command": "touch x"},
        })
    };
    let send = |payload| {
        shared.observe_in_lane(
            contracts::Actor::daemon(),
            &id,
            "1",
            Observation::Signal(payload),
        )
    };

    let (first, second) = tokio::join!(
        send(bash("PreToolUse")),
        send(serde_json::json!({"hook_event_name": "Stop"})),
    );
    first.unwrap();
    second.unwrap();

    let status = shared.runs().agent(&id).map(|agent| match &agent.slot {
        crate::Slot::Running(run) => run.view().status.as_ref().map(|status| status.kind),
        _ => panic!("not running"),
    });
    assert_eq!(status, Some(Some(contracts::Kind::Idle)));
}

struct Record {
    _dir: tempfile::TempDir,
    _tools: tempfile::TempDir,
    log: std::path::PathBuf,
    agents: Agents,
    ws: String,
    blobs: [String; 4],
}

fn kept_record() -> Record {
    use crate::rail::Written;
    use contracts::agent::NodeKind;
    let dir = tempfile::tempdir().unwrap();
    let (tools, log, git) = slow_git("0", dir.path());
    let bus = Bus::new();
    let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
    let agents = Agents::open_in(
        dir.path(),
        dir.path(),
        bus,
        terminals,
        Launcher::new(
            "claude",
            dir.path().join("claude.json"),
            dir.path().join("rup"),
            None,
        ),
        git,
        crate::Quiet::default().shared(),
    )
    .unwrap();
    let blobs = ["one\n", "two\n", "three\n", "new\n"].map(|text| {
        let file = dir.path().join("blob.txt");
        std::fs::write(&file, text).unwrap();
        let out = rpc::busy::command("git")
            .args(["hash-object", "-w", "blob.txt"])
            .current_dir(dir.path())
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    });
    let ws = agents
        .shared
        .rail()
        .insert(NodeKind::Workstream, "ws", None, None)
        .unwrap()
        .base
        .id;
    let repo = dir.path().display().to_string();
    let first = running_agent(&agents.shared, Some(&ws));
    let second = running_agent(&agents.shared, Some(&ws));
    let rail = agents.shared.rail();
    let write = |agent: &str, checkout: &str, path: &str, before: Option<&str>, after: &str| {
        let keeper = rail
            .changes_keeper(crate::AgentId::parse(agent).unwrap())
            .unwrap();
        rail.note_change(
            &keeper,
            &Written {
                repo: &repo,
                checkout,
                path,
                before,
                after: Some(after),
                too_large: false,
            },
        )
        .unwrap();
    };
    write(&first, "/gone/one", "x.rs", Some(&blobs[0]), &blobs[1]);
    write(&second, "/gone/two", "x.rs", Some(&blobs[0]), &blobs[2]);
    write(&first, "/gone/one", "y.rs", None, &blobs[3]);
    rail.hand_off(&[first, second]).unwrap();
    drop(rail);
    Record {
        _dir: dir,
        _tools: tools,
        log,
        agents,
        ws,
        blobs,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whc3a_a_workstream_answers_from_its_record() {
    let held = kept_record();
    let before = calls(&held.log);

    let groups = held.agents.owned_changes(&held.ws).await.unwrap().groups;

    assert_eq!(calls(&held.log), before);
    assert_eq!(groups.len(), 1);
    let files = &groups[0].files;
    let paths: Vec<&str> = files.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["x.rs", "y.rs"]);
    let checkouts: Vec<&str> = files[0]
        .parts
        .iter()
        .map(|part| part.checkout.as_str())
        .collect();
    assert_eq!(checkouts, ["/gone/one", "/gone/two"]);
    assert_eq!(files[0].parts[0].before.as_deref(), Some(&*held.blobs[0]));
    assert_eq!(files[0].parts[1].after.as_deref(), Some(&*held.blobs[2]));
    assert_eq!(files[0].parts[0].agents.len(), 1);
    assert_eq!(files[1].status, contracts::agent::ChangedStatus::Added);
    assert_eq!(files[1].parts[0].before, None);

    let agent = running_agent(&held.agents.shared, Some(&held.ws));
    let own = held.agents.owned_changes(&agent).await.unwrap();
    assert!(own.groups.is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whc3b_a_listed_part_opens_without_its_checkout() {
    use contracts::agent::{CompareRecord, CompareTarget, FileContent};
    let held = kept_record();
    let repo = held._dir.path().display().to_string();
    let open = |path: &'static str, before: Option<&String>, after: Option<&String>| {
        held.agents.compare_file(
            &held.ws,
            path,
            CompareTarget::Tree,
            None,
            None,
            Some(CompareRecord {
                repo: repo.clone(),
                before: before.cloned(),
                after: after.cloned(),
            }),
        )
    };

    let changed = open("x.rs", Some(&held.blobs[0]), Some(&held.blobs[2]))
        .await
        .unwrap();
    assert!(matches!(&changed.old, FileContent::Text { text, .. } if text == "one\n"));
    assert!(matches!(&changed.new, FileContent::Text { text, .. } if text == "three\n"));

    let added = open("y.rs", None, Some(&held.blobs[3])).await.unwrap();
    assert!(matches!(added.old, FileContent::Absent { .. }));
    assert!(matches!(&added.new, FileContent::Text { text, .. } if text == "new\n"));

    for (path, before, after) in [
        ("x.rs", Some(&held.blobs[1]), Some(&held.blobs[2])),
        ("z.rs", Some(&held.blobs[0]), Some(&held.blobs[2])),
    ] {
        let refused = open(path, before, after).await.unwrap_err();
        assert!(refused.message.starts_with("unsafe_path"), "{refused:?}");
    }
}
