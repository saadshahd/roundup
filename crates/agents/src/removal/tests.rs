#![allow(clippy::disallowed_methods)]
use std::collections::HashMap;
use std::sync::Arc;

use std::time::Duration;

use async_trait::async_trait;
use contracts::agent::{NodeKind, RemoveScope};
use contracts::terminal::ExitedEvent;
use contracts::{Actor, EventData, Kind};

use crate::{KillsTerminals, Observation, Run, Slot};

use crate::agent::Runs;
use crate::tests::*;

fn tool_calls(shared: &crate::Shared) -> HashMap<String, crate::claude_code::toolcall::Tracked> {
    shared
        .runs()
        .iter()
        .filter_map(|(id, agent)| Some((id.to_string(), agent.facts.tool_call.clone()?)))
        .collect()
}

fn record_call(shared: &crate::Shared, id: &str) {
    shared
        .observe(
            Actor::daemon(),
            id,
            "1",
            Observation::Signal(serde_json::json!({
                "hook_event_name": "PreToolUse", "tool_use_id": "call",
                "tool_name": "Bash", "tool_input": {"command": "pwd"}
            })),
        )
        .unwrap();
    assert!(tool_calls(shared).contains_key(id));
}

#[tokio::test]
async fn a3342a_removing_agents_leaves_no_tool_call_entries() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let survivor = running_agent(&shared, None);
    record_call(&shared, &survivor);
    let expected = tool_calls(&shared).clone();
    for finished in [false, true, false, true] {
        let id = running_agent(&shared, None);
        record_call(&shared, &id);
        if finished {
            shared.observe(Actor::daemon(), &id, "1", Observation::Signal(
                serde_json::json!({"hook_event_name": "PostToolUse", "tool_use_id": "call", "tool_response": "ok"})
            )).unwrap();
        }
        shared.remove(Actor::user(), &id).await.unwrap();
        assert_eq!(tool_calls(&shared), expected);
    }
    let silent = running_agent(&shared, None);
    shared.remove(Actor::user(), &silent).await.unwrap();
    assert_eq!(tool_calls(&shared), expected);
}

#[tokio::test]
async fn a3342a_a_late_signal_after_removal_adds_no_entry() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    record_call(&shared, &id);
    shared.remove(Actor::user(), &id).await.unwrap();
    assert!(tool_calls(&shared).is_empty());

    let error = shared
        .observe(
            Actor::daemon(),
            &id,
            "1",
            Observation::Signal(
                serde_json::json!({"hook_event_name": "PreToolUse", "tool_use_id": "late",
            "tool_name": "Read", "tool_input": {"file_path": "/late"}}),
            ),
        )
        .unwrap_err();

    assert_eq!(error.code, rpc::code::NOT_FOUND);
    assert!(tool_calls(&shared).is_empty());
    assert!(shared.tree().unwrap().is_empty());
}

#[tokio::test]
async fn a3342a_stopping_without_removal_keeps_the_last_call() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    record_call(&shared, &id);
    shared.observe(Actor::daemon(), &id, "1", Observation::Signal(
        serde_json::json!({"hook_event_name": "PostToolUse", "tool_use_id": "call", "tool_response": "ok"})
    )).unwrap();
    let before = tool_calls(&shared).clone();

    shared.stop(Actor::user(), &id).await.unwrap();

    assert_eq!(tool_calls(&shared), before);
    assert_eq!(
        shared.node(&id).unwrap().tool_call(),
        Some(&before[&id].call)
    );
}

#[tokio::test]
async fn a3342a_workstream_removal_prunes_only_its_agents() {
    let (_dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let outer = shared
        .rail()
        .insert(NodeKind::Group, "outer", None, None)
        .unwrap()
        .base
        .id;
    let ws = shared
        .rail()
        .insert(NodeKind::Workstream, "w", Some(&outer), None)
        .unwrap()
        .base
        .id;
    shared
        .rail()
        .allocate_attempt(crate::rail::agent_id(&ws).unwrap())
        .unwrap();
    shared
        .runs()
        .put(&ws, Slot::Running(Run::fixture(Arc::new(|| 0), true)));
    let finished = running_agent(&shared, Some(&ws));
    let living = running_agent(&shared, Some(&ws));
    let sibling = shared
        .rail()
        .insert(NodeKind::Workstream, "sibling", None, None)
        .unwrap()
        .base
        .id;
    let survivor = running_agent(&shared, Some(&sibling));
    for id in [&ws, &finished, &living, &survivor] {
        record_call(&shared, id);
    }
    shared
        .observe(
            Actor::daemon(),
            &finished,
            "1",
            Observation::Signal(serde_json::json!({"hook_event_name": "SessionEnd"})),
        )
        .unwrap();
    let before = tool_calls(&shared).clone();

    let removal = shared
        .remove_workstream(Actor::user(), &ws, RemoveScope::This)
        .await
        .unwrap();

    assert!(removal.removed.iter().any(|item| item.id == finished));
    assert!(removal.kept.iter().any(|item| item.id == living));
    assert_eq!(
        shared.node(&living).unwrap().parent.as_deref(),
        Some(outer.as_str())
    );
    assert_eq!(
        shared.node(&survivor).unwrap().parent.as_deref(),
        Some(sibling.as_str())
    );
    let calls = tool_calls(&shared);
    assert!(!calls.contains_key(&ws));
    assert!(!calls.contains_key(&finished));
    assert_eq!(calls.len(), 2);
    for id in [&living, &survivor] {
        assert_eq!(calls.get(id), before.get(id));
    }
}

/// A Door whose kill fails must not have its children lifted either: `stop` returning
/// early before it calls `lift_children` is what this proves.
#[tokio::test]
async fn a16_a_failed_stop_of_a_door_leaves_its_children_in_place() {
    let shared = shared_with_a_failing_kill();
    let group = shared
        .rail()
        .insert(NodeKind::Workstream, "g", None, None)
        .unwrap()
        .base
        .id;
    shared
        .rail()
        .allocate_attempt(crate::rail::agent_id(&group).unwrap())
        .unwrap();
    shared
        .runs()
        .put(&group, Slot::Running(Run::fixture(Arc::new(|| 0), true)));
    let child = shared
        .rail()
        .insert(NodeKind::Agent, "child", Some(&group), None)
        .unwrap()
        .base
        .id;

    shared.remove(Actor::daemon(), &group).await.unwrap_err();

    let tree = shared.rail().tree().unwrap();
    let child_node = tree.iter().find(|n| n.id == child).unwrap();
    assert_eq!(child_node.parent.as_deref(), Some(group.as_str()));
}
#[tokio::test]
async fn a16_a_failed_kill_of_a_terminal_returns_the_error_and_deletes_nothing() {
    let shared = shared_with_a_failing_kill();
    let id = terminal_node(&shared, None);

    let err = shared.remove(Actor::daemon(), &id).await.unwrap_err();

    assert_eq!(err.code, rpc::code::INTERNAL);
    assert_eq!(shared.rail().tree().unwrap().len(), 1);
}
#[tokio::test]
async fn d9_workstream_removal_enters_all_sixteen_stops_before_any_is_released() {
    struct Shutdown {
        entered: tokio::sync::mpsc::UnboundedSender<()>,
        release: tokio::sync::Semaphore,
    }
    #[async_trait]
    impl KillsTerminals for Shutdown {
        async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
            self.entered.send(()).unwrap();
            self.release.acquire().await.unwrap().forget();
            Ok(())
        }
    }
    let (entered, mut entries) = tokio::sync::mpsc::unbounded_channel();
    let shutdown = Arc::new(Shutdown {
        entered,
        release: tokio::sync::Semaphore::new(0),
    });
    let mut shared = shared_with_a_failing_kill();
    Arc::get_mut(&mut shared).unwrap().ending.kill = shutdown.clone();
    let ws = shared
        .rail()
        .insert(NodeKind::Workstream, "w", None, None)
        .unwrap()
        .base
        .id;
    for _ in 0..16 {
        let id = running_agent(&shared, Some(&ws));
        let mut runs = shared.runs();
        let Slot::Running(run) = runs.slot_mut(&id).unwrap() else {
            unreachable!()
        };
        run.observe(Observation::Signal(
            serde_json::json!({"hook_event_name": "SessionEnd"}),
        ));
    }
    let removal =
        shared.remove_workstream_with(Actor::daemon(), &ws, RemoveScope::This, |_, _| Ok(()));
    tokio::pin!(removal);
    // Entry/release proves overlap without depending on the OS's PTY hangup behavior.
    tokio::time::timeout(Duration::from_secs(5), async {
        for _ in 0..16 {
            tokio::select! {
                entry = entries.recv() => entry.unwrap(),
                result = &mut removal => panic!("stop completed before release: {result:?}"),
            }
        }
    })
    .await
    .expect("all sixteen shutdowns overlap");
    shutdown.release.add_permits(16);
    tokio::time::timeout(Duration::from_secs(5), removal)
        .await
        .unwrap()
        .unwrap();
    assert!(shared.rail().tree().unwrap().is_empty());
}
#[tokio::test]
async fn a34_a_failed_stop_waits_for_every_accepted_stop_before_returning() {
    struct Shutdown {
        entered: tokio::sync::mpsc::UnboundedSender<String>,
        release: tokio::sync::Semaphore,
    }
    #[async_trait]
    impl KillsTerminals for Shutdown {
        async fn kill(&self, id: &str) -> Result<(), rpc::RpcError> {
            self.entered.send(id.to_owned()).unwrap();
            if id == "failed" {
                return Err(rpc::RpcError::internal("shutdown refused"));
            }
            self.release.acquire().await.unwrap().forget();
            Ok(())
        }
    }
    let (entered, mut entries) = tokio::sync::mpsc::unbounded_channel();
    let shutdown = Arc::new(Shutdown {
        entered,
        release: tokio::sync::Semaphore::new(0),
    });
    let mut shared = shared_with_a_failing_kill();
    Arc::get_mut(&mut shared).unwrap().ending.kill = shutdown.clone();
    let ws = shared
        .rail()
        .insert(NodeKind::Workstream, "w", None, None)
        .unwrap()
        .base
        .id;
    let failed = running_agent(&shared, Some(&ws));
    let parked = running_agent(&shared, Some(&ws));
    for (id, terminal) in [(&failed, "failed"), (&parked, "parked")] {
        let mut runs = shared.runs();
        let Slot::Running(run) = runs.slot_mut(id).unwrap() else {
            unreachable!()
        };
        run.set_terminal_id(terminal.into());
        run.observe(Observation::Signal(
            serde_json::json!({"hook_event_name": "SessionEnd"}),
        ));
    }
    let mut before = shared.rail().tree().unwrap();
    before
        .iter_mut()
        .find(|node| node.id == parked)
        .unwrap()
        .door_mut()
        .unwrap()
        .terminal_id = None;
    let applied = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let applied_by_transaction = applied.clone();
    let removal =
        shared.remove_workstream_with(Actor::daemon(), &ws, RemoveScope::This, move |_, _| {
            applied_by_transaction.store(true, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        });
    tokio::pin!(removal);
    for _ in 0..2 {
        tokio::select! {
            entry = entries.recv() => { entry.unwrap(); }
            result = &mut removal => panic!("accepted stop abandoned: {result:?}"),
        }
    }
    // There is no completion signal while shutdown is deliberately parked.
    assert!(
        tokio::time::timeout(Duration::from_millis(100), &mut removal)
            .await
            .is_err()
    );
    shutdown.release.add_permits(1);
    let err = tokio::time::timeout(Duration::from_secs(5), removal)
        .await
        .unwrap()
        .unwrap_err();
    assert_eq!(err.code, rpc::code::INTERNAL);
    assert!(!applied.load(std::sync::atomic::Ordering::SeqCst));
    assert_eq!(shared.rail().tree().unwrap(), before);
    for id in [&failed, &parked] {
        let runs = shared.runs();
        let Slot::Running(run) = runs.slot(id).unwrap() else {
            unreachable!()
        };
        assert!(!run.closing());
    }
}
/// The Status a failed stop leaves (`done`, from `agent.stop`'s own Stopped observation, set
/// before the kill that then fails) is exactly what lets a second `rail.remove` retry and
/// succeed.
#[tokio::test]
async fn a3342a_a_failed_removal_keeps_the_entries() {
    let (_dir, shared) = shared_with_a_flaky_kill();
    let id = running_agent(&shared, None);
    record_call(&shared, &id);
    let before = tool_calls(&shared).clone();

    let err = shared.remove(Actor::daemon(), &id).await.unwrap_err();

    assert_eq!(err.code, rpc::code::INTERNAL);
    let node = shared.node(&id).unwrap();
    assert_eq!(node.status().unwrap().kind, Kind::Done);
    assert_eq!(tool_calls(&shared), before);

    shared.remove(Actor::daemon(), &id).await.unwrap();

    assert!(shared.rail().tree().unwrap().is_empty());
    assert!(tool_calls(&shared).is_empty());
}
/// `remove`'s eviction of `id` from `runs` can race a Terminal exit already in flight: the
/// watcher must end quietly, not panic through `REGISTERED`'s `.expect`.
#[tokio::test(start_paused = true)]
async fn a16_a_terminal_exit_after_its_id_is_evicted_from_runs_does_not_panic_the_watcher() {
    let w = Watched::start();
    w.shared.runs().forget("1");

    w.send(EventData::TerminalExited(ExitedEvent {
        id: "1".into(),
        code: Some(0),
    }));

    tokio::time::timeout(PATIENCE, w.watcher)
        .await
        .expect("the watch ends")
        .unwrap();
}

#[tokio::test]
async fn a3342a_a_failed_deletion_keeps_the_entries() {
    for workstream in [false, true] {
        let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let ws = workstream.then(|| {
            shared
                .rail()
                .insert(NodeKind::Workstream, "w", None, None)
                .unwrap()
                .base
                .id
        });
        let id = running_agent(&shared, ws.as_deref());
        record_call(&shared, &id);
        if workstream {
            shared
                .observe(
                    Actor::daemon(),
                    &id,
                    "1",
                    Observation::Signal(serde_json::json!({"hook_event_name": "SessionEnd"})),
                )
                .unwrap();
        }
        let before = tool_calls(&shared).clone();
        let db = rusqlite::Connection::open(dir.path().join("agents.db")).unwrap();
        db.execute_batch("CREATE TRIGGER fail_delete BEFORE DELETE ON nodes BEGIN SELECT RAISE(ABORT,'delete refused'); END;").unwrap();
        let error = if let Some(ws) = &ws {
            shared
                .remove_workstream(Actor::user(), ws, RemoveScope::This)
                .await
                .unwrap_err()
        } else {
            shared.remove(Actor::user(), &id).await.unwrap_err()
        };
        assert_eq!(error.code, rpc::code::INTERNAL);
        assert_eq!(shared.tree().unwrap().len(), if workstream { 2 } else { 1 });
        assert_eq!(shared.node(&id).unwrap().status().unwrap().kind, Kind::Done);
        assert_eq!(tool_calls(&shared), before);
        db.execute_batch("DROP TRIGGER fail_delete").unwrap();
        if let Some(ws) = &ws {
            shared
                .remove_workstream(Actor::user(), ws, RemoveScope::This)
                .await
                .unwrap();
        } else {
            shared.remove(Actor::user(), &id).await.unwrap();
        }
        assert!(shared.tree().unwrap().is_empty());
        assert!(tool_calls(&shared).is_empty());
    }
}

#[tokio::test]
async fn a16_a_workstreams_failed_delete_leaves_its_children_under_it() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let group = shared
        .rail()
        .insert(NodeKind::Workstream, "group", None, None)
        .unwrap()
        .base
        .id;
    let child = running_agent(&shared, Some(&group));
    let db = rusqlite::Connection::open(dir.path().join("agents.db")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_delete BEFORE DELETE ON nodes BEGIN SELECT RAISE(ABORT,'delete refused'); END;").unwrap();
    let error = shared.remove(Actor::user(), &group).await.unwrap_err();
    assert_eq!(error.code, rpc::code::INTERNAL);
    assert_eq!(
        shared.node(&child).unwrap().parent.as_deref(),
        Some(group.as_str())
    );
    db.execute_batch("DROP TRIGGER fail_delete").unwrap();
    shared.remove(Actor::user(), &group).await.unwrap();
    let tree = shared.tree().unwrap();
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].id, child);
    assert_eq!(tree[0].parent, None);
}

fn slow_git_removal() -> (
    tempfile::TempDir,
    Arc<crate::Shared>,
    String,
    tempfile::TempDir,
) {
    use std::os::unix::fs::PermissionsExt;
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let tools = tempfile::tempdir().unwrap();
    let real = String::from_utf8(
        rpc::busy::command("which")
            .arg("git")
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    let wrapper = tools.path().join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\n\
             if [ \"$1 $2\" = \"worktree remove\" ]; then sleep 0.6; fi\n\
             exec {} \"$@\"\n",
            real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools.path());
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    let git = crate::worktree::Git::with_path(path);
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "ae@example.com"],
        vec!["config", "user.name", "AE"],
        vec!["commit", "-q", "--allow-empty", "-m", "AE"],
    ] {
        assert!(
            rpc::busy::command("git")
                .args(&args)
                .current_dir(dir.path())
                .status()
                .unwrap()
                .success()
        );
    }
    let plan = git.plan(dir.path(), "ae").unwrap();
    let worktree = git.provision(dir.path(), &plan).unwrap();
    let shared = {
        let Ok(mut shared) = Arc::try_unwrap(shared) else {
            panic!("a second holder of Shared");
        };
        shared.git = git;
        Arc::new_cyclic(|me| {
            shared.me = me.clone();
            shared
        })
    };
    let id = running_agent(&shared, None);
    shared
        .rail()
        .set_worktree(
            crate::rail::agent_id(&id).unwrap(),
            &contracts::agent::Worktree {
                path: worktree.path.display().to_string(),
                branch: worktree.branch.clone(),
                base: worktree.base.clone(),
                adopted: false,
            },
            None,
        )
        .unwrap();
    (dir, shared, id, tools)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ae11666c_agent_tree_answers_while_removal_git_runs() {
    let (dir, shared, id, _tools) = slow_git_removal();
    let db = rusqlite::Connection::open(dir.path().join("agents.db")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_delete BEFORE DELETE ON nodes BEGIN SELECT RAISE(ABORT,'delete refused'); END;").unwrap();

    let started = std::time::Instant::now();
    let mut removal = tokio::spawn({
        let shared = Arc::clone(&shared);
        let id = id.clone();
        async move { shared.remove(Actor::user(), &id).await }
    });
    let mut slowest = Duration::ZERO;
    let mut every = tokio::time::interval(Duration::from_millis(5));
    let removal = loop {
        tokio::select! {
            done = &mut removal => break done,
            _ = every.tick() => {
                let asked = std::time::Instant::now();
                assert_eq!(shared.tree().unwrap().len(), 1);
                slowest = slowest.max(asked.elapsed());
            }
        }
    };
    let error = removal.unwrap().unwrap_err();

    assert_eq!(error.code, rpc::code::INTERNAL);
    assert!(
        started.elapsed() >= Duration::from_millis(500),
        "the restore never ran slow"
    );
    assert!(slowest < Duration::from_millis(50), "tree took {slowest:?}");
    assert_eq!(shared.tree().unwrap().len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ae11804d_agent_tree_answers_while_removal_succeeds_slowly() {
    let (_dir, shared, id, _tools) = slow_git_removal();
    let started = std::time::Instant::now();
    let mut removal = tokio::spawn({
        let shared = Arc::clone(&shared);
        let id = id.clone();
        async move { shared.remove(Actor::user(), &id).await }
    });
    let mut slowest = Duration::ZERO;
    let mut every = tokio::time::interval(Duration::from_millis(5));
    let removal = loop {
        tokio::select! {
            done = &mut removal => break done,
            _ = every.tick() => {
                let asked = std::time::Instant::now();
                shared.tree().unwrap();
                slowest = slowest.max(asked.elapsed());
            }
        }
    };
    removal.unwrap().unwrap();

    assert!(
        started.elapsed() >= Duration::from_millis(500),
        "git never ran slow"
    );
    assert!(slowest < Duration::from_millis(50), "tree took {slowest:?}");
    assert!(shared.tree().unwrap().is_empty());
}
