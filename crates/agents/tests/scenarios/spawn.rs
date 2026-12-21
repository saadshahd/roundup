use std::path::Path;

use agents::worktree::Git;
use contracts::Kind;
use contracts::agent::NodeKind;
use rpc::Module;
use rpc::code;
use serde_json::{Value, json};

use crate::common::{Fixture, PATIENCE, hold_starts, release, status_of, until_file};
use crate::worktrees::{git_state, set_worktrees, wrapped_git};

#[tokio::test]
async fn a4_spawn_runs_claude_with_the_agents_settings_and_lists_an_agent() {
    let mut f = Fixture::running("echo \"$@\" > \"$(dirname \"$0\")/argv\"; sleep 30");
    f.changed();
    let node = f.spawn(None, None).await.unwrap();

    assert_eq!(node.kind(), NodeKind::Agent);
    assert!(node.terminal_id().is_some());
    assert_eq!(node.status().map(|s| s.kind), Some(Kind::Working));
    assert_eq!(f.tree().await, std::slice::from_ref(&node));
    assert_eq!(f.changed(), 2, "the starting row, then the started one");

    let argv = until_file(&f.dir.path().join("argv")).await;
    let settings = argv
        .trim()
        .strip_prefix("--settings ")
        .and_then(|rest| rest.split(' ').next())
        .expect("--settings first");
    let settings: Value =
        serde_json::from_str(&std::fs::read_to_string(settings).unwrap()).unwrap();
    assert_eq!(
        shlex::split(
            settings["hooks"]["Stop"][0]["hooks"][0]["command"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        [
            "ROUNDUP_ATTEMPT=1",
            f.dir.path().join("rup").to_str().unwrap(),
            "signal",
            &node.id,
        ]
    );
    let trusted = f.dir.path().canonicalize().unwrap();
    let config: Value =
        serde_json::from_str(&std::fs::read_to_string(f.dir.path().join("claude.json")).unwrap())
            .unwrap();
    assert_eq!(
        config["projects"][trusted.to_str().unwrap()]["hasTrustDialogAccepted"],
        true
    );
}

#[tokio::test]
async fn a4_spawn_nests_under_a_workstream_and_never_under_an_agent() {
    let f = Fixture::running("sleep 30");
    let workstream = f.workstream("team", None).await;
    let child = f.spawn(Some(&workstream), None).await.unwrap();
    assert_eq!(child.parent.as_deref(), Some(workstream.as_str()));

    let err = f.spawn(Some(&child.id), None).await.unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert_eq!(f.tree().await.len(), 2);
}

#[tokio::test]
async fn a4_a_cwd_outside_the_project_folder_is_refused_and_leaves_nothing() {
    let f = Fixture::running("sleep 30");
    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": "/usr", "prompt": null, "parent": null}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(f.tree().await.is_empty());
    assert!(!f.dir.path().join("claude.json").exists());
}

#[tokio::test]
async fn a4_a_spawn_that_cannot_start_leaves_no_agent_behind() {
    let f = Fixture::running("sleep 30");
    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": "/no/such/dir", "prompt": null, "parent": null}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(f.tree().await.is_empty());
}

#[tokio::test]
async fn a3_a_clean_exit_makes_the_agent_done() {
    let f = Fixture::running("exit 0");
    let node = f.spawn(None, None).await.unwrap();
    let tree = f
        .until(|t| status_of(t, &node.id).kind != Kind::Working)
        .await;
    assert_eq!(status_of(&tree, &node.id).kind, Kind::Done);
}

#[tokio::test]
async fn a3_a_non_zero_exit_makes_the_agent_an_error() {
    let f = Fixture::running("exit 3");
    let node = f.spawn(None, None).await.unwrap();
    let tree = f
        .until(|t| status_of(t, &node.id).kind != Kind::Working)
        .await;
    let status = status_of(&tree, &node.id);
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Error, "exited 3")
    );
}

#[tokio::test]
async fn a2_a_star_title_from_the_terminal_ends_working() {
    let f = Fixture::running("printf '\\033]0;\\342\\234\\263 Claude Code\\007'; sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    let tree = f
        .until(|t| status_of(t, &node.id).kind != Kind::Working)
        .await;
    assert_eq!(status_of(&tree, &node.id).kind, Kind::Idle);
}

#[tokio::test]
async fn a8_an_agent_whose_terminal_is_gone_comes_back_done() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    let tree = f.reopen().tree().await;
    assert_eq!(tree[0].id, node.id);
    assert_eq!(tree[0].status().map(|s| s.kind), Some(Kind::Done));
    assert_eq!(tree[0].terminal_id(), None);
}

#[tokio::test]
async fn a4_a_missing_claude_leaves_no_agent_and_no_settings_file() {
    let f = Fixture::running("sleep 30");
    std::fs::remove_file(f.dir.path().join("fake-claude")).unwrap();
    f.spawn(None, None).await.unwrap_err();
    assert!(f.tree().await.is_empty());
    let left: Vec<_> = std::fs::read_dir(f.dir.path().join("agents"))
        .map(|entries| entries.map(|e| e.unwrap().file_name()).collect())
        .unwrap_or_default();
    assert!(left.is_empty(), "left behind: {left:?}");
}

const SIZE_PROGRAM: &str = r#"exec python3 -c '
import os, signal

def draw(marker):
    size = os.get_terminal_size(0)
    print("\033[2J\033[H" + marker + " %d %d pid=%d" % (size.columns, size.lines, os.getpid()), flush=True)

signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGWINCH})
draw("first")
while True:
    signal.sigwait({signal.SIGWINCH})
    draw("later")
'"#;

async fn size_report(f: &Fixture, id: &str, marker: &str) -> String {
    let mut output = f.terminals.subscribe_output(id).unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        loop {
            let screen = f.terminals.read_screen(id, None).unwrap();
            let text = screen.lines.join("\n");
            if text.contains(marker) {
                return text;
            }
            assert!(
                output.next().await.is_some(),
                "program closed its PTY: {:?}",
                f.terminals.read_screen(id, None).unwrap().lines
            );
        }
    })
    .await
    .expect("program reports its actual PTY size")
}

#[tokio::test]
async fn u4590_agent_and_door_start_at_supplied_size_before_the_first_draw() {
    for method in ["agent.spawn", "rail.startDoor"] {
        let f = Fixture::running(SIZE_PROGRAM);
        let params = if method == "agent.spawn" {
            json!({"cwd": f.dir.path(), "cols": 113, "rows": 37})
        } else {
            let id = f.workstream("sized", None).await;
            json!({"id": id, "cols": 113, "rows": 37})
        };
        let node = f.call(method, params).await.unwrap();
        let id = node["terminal_id"].as_str().unwrap();
        let original = f.terminals.list().await;
        let first = size_report(&f, id, "first").await;
        assert!(first.contains("first 113 37"), "{method}: {first}");
        let pid = first.split("pid=").nth(1).unwrap().trim();
        f.terminals.resize(id, 97, 31).await.unwrap();
        assert!(
            size_report(&f, id, "later")
                .await
                .contains(&format!("later 97 31 pid={pid}")),
            "{method}"
        );
        assert_eq!(
            f.terminals.list().await[0].incarnation,
            original[0].incarnation
        );
        assert_eq!(f.terminals.list().await.len(), 1);
    }
}

#[tokio::test]
async fn ts9271_agent_starts_at_projects_last_app_resize_and_keeps_it_after_close() {
    use rpc::Module;

    let f = Fixture::running(SIZE_PROGRAM);
    let opened = f.call("terminal.open", json!({})).await.unwrap();
    let shell_id = opened["terminal_id"].as_str().unwrap();

    f.terminals
        .call(
            &f.ctx(),
            "terminal.resize",
            json!({"id": shell_id, "cols": 153, "rows": 46}),
        )
        .await
        .unwrap();
    let agent_ctx = rpc::Ctx {
        actor: contracts::Actor {
            kind: contracts::ActorKind::Agent,
            id: "1".into(),
            parent: None,
        },
        ..f.ctx()
    };
    f.terminals
        .call(
            &agent_ctx,
            "terminal.resize",
            json!({"id": shell_id, "cols": 60, "rows": 20}),
        )
        .await
        .unwrap();
    f.terminals.resize(shell_id, 42, 22).await.unwrap();
    f.terminals.close(shell_id).await.unwrap();

    let node = f
        .call("agent.spawn", json!({"cwd": f.dir.path()}))
        .await
        .unwrap();
    let tid = node["terminal_id"].as_str().unwrap();
    let first = size_report(&f, tid, "first").await;
    assert!(first.contains("first 153 46"), "{first}");

    f.terminals
        .call(
            &f.ctx(),
            "terminal.resize",
            json!({"id": tid, "cols": 140, "rows": 40}),
        )
        .await
        .unwrap();
    let door = f.workstream("wide", None).await;
    let started = f.call("rail.startDoor", json!({"id": door})).await.unwrap();
    let door_tid = started["terminal_id"].as_str().unwrap();
    let door_first = size_report(&f, door_tid, "first").await;
    assert!(door_first.contains("first 140 40"), "{door_first}");
}

#[tokio::test]
async fn ts9271_agent_falls_back_to_80x24_and_keeps_caller_size() {
    use rpc::Module;

    let f = Fixture::running(SIZE_PROGRAM);
    let node = f
        .call("agent.spawn", json!({"cwd": f.dir.path()}))
        .await
        .unwrap();
    let first_tid = node["terminal_id"].as_str().unwrap();
    let first = size_report(&f, first_tid, "first").await;
    assert!(first.contains("first 80 24"), "{first}");

    f.terminals
        .call(
            &f.ctx(),
            "terminal.resize",
            json!({"id": first_tid, "cols": 153, "rows": 46}),
        )
        .await
        .unwrap();
    let explicit = f
        .call(
            "agent.spawn",
            json!({"cwd": f.dir.path(), "cols": 113, "rows": 37}),
        )
        .await
        .unwrap();
    let explicit_tid = explicit["terminal_id"].as_str().unwrap();
    let explicit_first = size_report(&f, explicit_tid, "first").await;
    assert!(explicit_first.contains("first 113 37"), "{explicit_first}");
}

#[tokio::test]
async fn u4590_invalid_launch_size_leaves_no_agent_or_terminal() {
    for method in [
        "agent.spawn",
        "rail.startDoor",
        "terminal.open",
        "agent.run",
    ] {
        let f = Fixture::running(SIZE_PROGRAM);
        let mut params = match method {
            "agent.spawn" => json!({"cwd": f.dir.path()}),
            "rail.startDoor" => json!({"id": f.workstream("sized", None).await}),
            "agent.run" => {
                json!({"id": f.spawn(None, None).await.unwrap().id, "command": ["/bin/sh", "-c", SIZE_PROGRAM]})
            }
            _ => json!({}),
        };
        let before = f.tree().await;
        let terminals = f.terminals.list().await.len();
        for (cols, rows) in [(0, 37), (113, 0), (-1, 37), (113, 65_536)] {
            params["cols"] = json!(cols);
            params["rows"] = json!(rows);
            assert_eq!(
                f.call(method, params.clone()).await.unwrap_err().code,
                rpc::code::INVALID_PARAMS,
                "{method}: {cols}x{rows}"
            );
            assert_eq!(f.tree().await, before);
            assert_eq!(f.terminals.list().await.len(), terminals);
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn u6000e_spawn_held_at_the_worktree_step_already_lists_a_starting_node() {
    let f = std::sync::Arc::new(Fixture::running("sleep 30"));
    let mut events = f.bus.subscribe();
    let config = hold_starts(&f);
    let spawning = {
        let f = std::sync::Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    let tree = f.until(|t| !t.is_empty()).await;

    assert_eq!(status_of(&tree, &tree[0].id).label, "starting");
    let published = tokio::time::timeout(PATIENCE, async {
        while !matches!(
            events.recv().await.unwrap().data,
            contracts::EventData::RailChanged
        ) {}
    })
    .await;
    let again = std::iter::from_fn(|| events.try_recv().ok())
        .filter(|event| matches!(event.data, contracts::EventData::RailChanged))
        .count();
    release(config).await;
    assert!(published.is_ok(), "published before the launch steps");
    assert_eq!(again, 0, "published once before the launch steps");
    spawning.await.unwrap().unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn u6000e_a_failed_spawn_leaves_no_starting_node() {
    let f = std::sync::Arc::new(Fixture::running("sleep 30"));
    let config = hold_starts(&f);
    let spawning = {
        let f = std::sync::Arc::clone(&f);
        tokio::spawn(async move { f.spawn(None, None).await })
    };
    f.until(|t| {
        t.iter()
            .any(|n| n.status().is_some_and(|s| s.label == "starting"))
    })
    .await;
    std::fs::remove_file(f.dir.path().join("fake-claude")).unwrap();
    release(config).await;
    spawning.await.unwrap().unwrap_err();

    assert!(f.tree().await.is_empty());
}

#[tokio::test]
async fn lc1_a_corrupt_lean_file_fails_the_start() {
    let f = Fixture::running("sleep 30");
    std::fs::create_dir_all(f.dir.path().join("agents")).unwrap();
    std::fs::write(f.dir.path().join("agents/1.lean.json"), "{").unwrap();

    let err = f.spawn(None, None).await.unwrap_err();

    assert!(err.message.contains("1.lean.json"), "{}", err.message);
    assert!(f.terminals.list().await.is_empty());
}

mod pin {
    use contracts::agent::{Order, Pin};
    use rpc::code;
    use serde_json::{Value, json};

    use crate::common::{Fixture, star, until_file};
    use crate::orders::{full_order, recording, signal, spawn_by};

    const ORDER: &str = "port the parser\n\nDone when: the parser tests pass\n\nLimits:\n- touch no CI file\n- do not push";
    const HINT: &str = r#"When done, call `message_report` with {"key":"report-1","delivery":"1","target":{"id":"<what you changed>","revision":"<its revision>"},"result":"<what you did>","next":"<what comes next, or empty>","state":"reported","check":{"kind":"unsupported","source":"<what you checked>"}}; add `output` only when you published a Deliverable. A key is spent once used: a changed report for the same delivery takes `report-1-2`, `-3` and so on. Then end."#;

    fn pin(facts: &[&str], draft: Option<&str>) -> Pin {
        Pin {
            facts: facts.iter().map(|fact| (*fact).to_owned()).collect(),
            draft: draft.map(str::to_owned),
        }
    }

    async fn child_with(f: &Fixture, pin: Option<&Pin>) -> String {
        let parent = f.workstream("team", None).await;
        let mut params = json!({"order": full_order()});
        if let Some(pin) = pin {
            params["pin"] = serde_json::to_value(pin).unwrap();
        }
        spawn_by(f, &parent, params).await.unwrap().base.id
    }

    async fn first_steer(f: &Fixture, child: &str) -> String {
        until_file(&f.dir.path().join("ready")).await;
        star(f.dir.path());
        signal(f, child, "SessionStart").await;
        f.until_inbox(1).await.remove(0).1
    }

    #[tokio::test]
    async fn a8645e_a_spawned_child_holds_the_pin_byte_for_byte() {
        let f = Fixture::running("sleep 30");
        let given = pin(
            &["  fact one\n", "факт два \u{1f600}", ""],
            Some("https://x/y z"),
        );
        let child = child_with(&f, Some(&given)).await;
        assert_eq!(f.agents.pin(&child).unwrap(), Some(given));

        let empty = pin(&[], None);
        let other = child_with(&f, Some(&empty)).await;
        assert_eq!(f.agents.pin(&other).unwrap(), Some(empty));
    }

    #[tokio::test]
    async fn a8645e_the_pin_survives_reopen() {
        let f = Fixture::running("sleep 30");
        let given = pin(&["a", "b"], Some("link"));
        let child = child_with(&f, Some(&given)).await;
        let f = f.reopen();
        assert_eq!(f.agents.pin(&child).unwrap(), Some(given));
    }

    #[tokio::test]
    async fn a8645e_a_user_started_agent_has_no_pin() {
        let f = Fixture::running("sleep 30");
        let user = f.spawn(None, Some("do it")).await.unwrap();
        assert_eq!(f.agents.pin(&user.id).unwrap(), None);
        let child = child_with(&f, None).await;
        assert_eq!(f.agents.pin(&child).unwrap(), None);
    }

    #[tokio::test]
    async fn a8645f_the_steer_ends_with_the_pin_line() {
        let f = recording();
        let child = child_with(&f, Some(&pin(&["a", "b", "c"], Some("link")))).await;
        assert_eq!(
            first_steer(&f, &child).await,
            format!(
                "{ORDER}\n\n{HINT}\n\nPinned: 3 facts and a draft. Read them with agent_context before you start."
            )
        );
    }

    #[tokio::test]
    async fn a8645f_the_line_counts_one_fact_and_leaves_out_an_absent_draft() {
        let f = recording();
        let child = child_with(&f, Some(&pin(&["a"], None))).await;
        assert_eq!(
            first_steer(&f, &child).await,
            format!(
                "{ORDER}\n\n{HINT}\n\nPinned: 1 fact. Read them with agent_context before you start."
            )
        );
        let g = recording();
        let child = child_with(&g, Some(&pin(&[], Some("link")))).await;
        assert_eq!(
            first_steer(&g, &child).await,
            format!(
                "{ORDER}\n\n{HINT}\n\nPinned: a draft. Read it with agent_context before you start."
            )
        );
    }

    fn order_detailed(details: String) -> Value {
        json!({"prompt": details, "order": {"kind": "work", "ask": "port the parser", "done": "the parser tests pass", "limits": ["touch no CI file", "do not push"]}})
    }

    #[tokio::test]
    async fn fpc3_a_pin_line_over_the_limit_is_refused_at_the_spawn() {
        let f = recording();
        let parent = f.workstream("team", None).await;
        let mut params = order_detailed("p".repeat(8067));
        params["pin"] = serde_json::to_value(pin(&["a"], None)).unwrap();
        let before = f.tree().await.len();
        let err = spawn_by(&f, &parent, params).await.unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.contains("body must be 1 to 8192 bytes"));
        assert_eq!(f.tree().await.len(), before);

        let g = recording();
        let parent = g.workstream("team", None).await;
        let mut params = order_detailed("p".repeat(4096));
        params["pin"] = serde_json::to_value(pin(&["a"], None)).unwrap();
        let child = spawn_by(&g, &parent, params).await.unwrap().base.id;
        assert!(first_steer(&g, &child).await.ends_with("before you start."));
    }

    #[tokio::test]
    async fn fpc4_a_refused_spawn_names_the_size_of_the_order_text() {
        let f = recording();
        let parent = f.workstream("team", None).await;
        let params = order_detailed("p".repeat(8100));
        let before = f.tree().await.len();
        let err = spawn_by(&f, &parent, params).await.unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        let rest = err
            .message
            .strip_prefix("body must be 1 to 8192 bytes; the order text is ")
            .unwrap();
        let (size, rest) = rest.split_once(" bytes, ").unwrap();
        let size: usize = size.parse().unwrap();
        let lines = "port the parser".len()
            + "\n\nDone when: the parser tests pass".len()
            + "\n\nLimits:\n- touch no CI file\n- do not push".len()
            + "\n\nDetails:\n".len();
        assert!(size >= 8100 + lines, "{size}");
        assert_eq!(rest, format!("{} over", size - 8192));
        assert_eq!(f.tree().await.len(), before);
    }

    #[tokio::test]
    async fn a8645f_a_child_without_a_pin_gets_o9s_steer() {
        let f = recording();
        let child = child_with(&f, None).await;
        assert_eq!(first_steer(&f, &child).await, format!("{ORDER}\n\n{HINT}"));
    }

    #[tokio::test]
    async fn a8645g_the_pin_stays_after_set_order_and_resume() {
        let f = Fixture::running("sleep 30");
        let given = pin(&["a"], Some("link"));
        let child = child_with(&f, Some(&given)).await;
        f.call(
            "agent.setOrder",
            json!({"id": child, "order": Order::work("something else")}),
        )
        .await
        .unwrap();
        assert_eq!(f.agents.pin(&child).unwrap(), Some(given.clone()));
        let f = f.reopen();
        assert_eq!(f.agents.pin(&child).unwrap(), Some(given));
    }

    async fn spawn_with_chars(
        f: &Fixture,
        facts: &[usize],
        draft: Option<usize>,
    ) -> Result<String, rpc::RpcError> {
        let parent = f.workstream("team", None).await;
        let given = Pin {
            facts: facts.iter().map(|n| "é".repeat(*n)).collect(),
            draft: draft.map(|n| "x".repeat(n)),
        };
        let before = f.tree().await;
        let result = spawn_by(f, &parent, json!({"order": full_order(), "pin": given})).await;
        if result.is_err() {
            assert_eq!(f.tree().await, before);
        }
        result.map(|node| node.base.id)
    }

    #[tokio::test]
    async fn a8645h_8000_characters_pass() {
        let f = Fixture::running("sleep 30");
        let child = spawn_with_chars(&f, &[4000, 3000], Some(1000))
            .await
            .unwrap();
        assert_eq!(f.agents.pin(&child).unwrap().unwrap().chars(), 8000);
    }

    #[tokio::test]
    async fn a8645h_8001_characters_fail_naming_the_size() {
        let f = Fixture::running("sleep 30");
        let err = spawn_with_chars(&f, &[4000, 3000], Some(1001))
            .await
            .unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS);
        assert!(err.message.contains("8001"), "{}", err.message);
    }

    #[tokio::test]
    async fn a8645h_a_long_pin_is_no_order_error() {
        let f = Fixture::running("sleep 30");
        let child = spawn_with_chars(&f, &[8000], None).await.unwrap();
        assert!(f.agents.pin(&child).unwrap().is_some());
    }

    async fn check(
        f: &Fixture,
        caller: &str,
        child: &str,
        verdicts: Value,
    ) -> Result<Value, rpc::RpcError> {
        let ctx = rpc::Ctx {
            actor: contracts::Actor {
                kind: contracts::ActorKind::Agent,
                id: caller.into(),
                parent: None,
            },
            ..f.ctx()
        };
        let params = serde_json::from_value(json!({"agent": child, "verdicts": verdicts}))
            .map_err(|err| rpc::RpcError::new(rpc::code::INVALID_PARAMS, err.to_string()))?;
        f.agents
            .check_report(&ctx, params)
            .map(|notes| json!(notes))
    }

    async fn checks(f: &Fixture, child: &str) -> Value {
        serde_json::to_value(f.agents.pin_checks(child).unwrap()).unwrap()
    }

    async fn pinned_child(f: &Fixture) -> (String, String) {
        let parent = f.workstream("team", None).await;
        let params = json!({"order": full_order(), "pin": pin(&["a", "b", "c"], None)});
        let child = spawn_by(f, &parent, params).await.unwrap().base.id;
        (parent, child)
    }

    #[tokio::test]
    async fn a8646a_a_check_is_recorded_on_the_child_node_per_fact() {
        let f = Fixture::running("sleep 30");
        let (parent, child) = pinned_child(&f).await;
        assert_eq!(checks(&f, &child).await, Value::Null);
        check(
            &f,
            &parent,
            &child,
            json!([
                {"fact": 3, "kind": "clashed", "note": "test vs pick"},
                {"fact": 1, "kind": "held"},
            ]),
        )
        .await
        .unwrap();
        assert_eq!(
            checks(&f, &child).await,
            json!([
                {"fact": 1, "kind": "held"},
                {"fact": 3, "kind": "clashed", "note": "test vs pick"},
            ])
        );
    }

    #[tokio::test]
    async fn a8646a_a_later_held_marks_a_drift_fixed() {
        let f = Fixture::running("sleep 30");
        let (parent, child) = pinned_child(&f).await;
        let drifted = json!([{"fact": 2, "kind": "drifted", "note": "built it"}]);
        check(&f, &parent, &child, drifted).await.unwrap();
        check(&f, &parent, &child, json!([{"fact": 2, "kind": "held"}]))
            .await
            .unwrap();
        assert_eq!(
            checks(&f, &child).await,
            json!([{"fact": 2, "kind": "held", "note": "built it", "fixed": true}])
        );
    }

    #[tokio::test]
    async fn a8654a_a_held_after_a_drift_keeps_the_note_and_sets_fixed() {
        let f = Fixture::running("sleep 30");
        let (parent, child) = pinned_child(&f).await;
        let verdicts = json!([
            {"fact": 1, "kind": "held"},
            {"fact": 2, "kind": "drifted", "note": "built it"},
            {"fact": 3, "kind": "clashed", "note": "test says no"},
        ]);
        check(&f, &parent, &child, verdicts).await.unwrap();
        let held = json!([
            {"fact": 1, "kind": "held"},
            {"fact": 2, "kind": "held"},
            {"fact": 3, "kind": "held"},
        ]);
        check(&f, &parent, &child, held.clone()).await.unwrap();
        check(&f, &parent, &child, held).await.unwrap();
        assert_eq!(
            checks(&f, &child).await,
            json!([
                {"fact": 1, "kind": "held"},
                {"fact": 2, "kind": "held", "note": "built it", "fixed": true},
                {"fact": 3, "kind": "clashed", "note": "test says no"},
            ])
        );
    }

    #[tokio::test]
    async fn a8646a_a_bad_check_changes_nothing() {
        let f = Fixture::running("sleep 30");
        let (parent, child) = pinned_child(&f).await;
        let unpinned = f.spawn(Some(&parent), Some("x")).await.unwrap().id.clone();
        let held = json!([{"fact": 1, "kind": "held"}]);
        let cases = [
            (
                &parent,
                &child,
                json!([{"fact": 4, "kind": "held"}]),
                code::INVALID_PARAMS,
            ),
            (
                &parent,
                &child,
                json!([{"fact": 0, "kind": "held"}]),
                code::INVALID_PARAMS,
            ),
            (
                &parent,
                &child,
                json!([{"fact": 1, "kind": "drifted"}]),
                code::INVALID_PARAMS,
            ),
            (
                &parent,
                &child,
                json!([{"fact": 1, "kind": "clashed", "note": " "}]),
                code::INVALID_PARAMS,
            ),
            (
                &parent,
                &child,
                json!([{"fact": 1, "kind": "drifted", "note": "a\nb\nc"}]),
                code::INVALID_PARAMS,
            ),
            (
                &parent,
                &child,
                json!([held[0], {"fact": 9, "kind": "held"}]),
                code::INVALID_PARAMS,
            ),
            (&parent, &unpinned, held.clone(), code::INVALID_PARAMS),
            (&parent, &"999".to_owned(), held.clone(), code::NOT_FOUND),
            (&"someone".to_owned(), &child, held.clone(), code::FORBIDDEN),
        ];
        for (caller, agent, verdicts, expected) in cases {
            let err = check(&f, caller, agent, verdicts.clone())
                .await
                .unwrap_err();
            assert_eq!(err.code, expected, "{verdicts}: {}", err.message);
        }
        assert_eq!(checks(&f, &child).await, Value::Null);
    }

    #[tokio::test]
    async fn a8646d_a_repeated_fact_is_refused_and_changes_nothing() {
        let f = Fixture::running("sleep 30");
        let (parent, child) = pinned_child(&f).await;
        let twice = json!([
            {"fact": 2, "kind": "drifted", "note": "x"},
            {"fact": 2, "kind": "held"},
        ]);
        let err = check(&f, &parent, &child, twice).await.unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.contains('2'), "{}", err.message);
        assert_eq!(checks(&f, &child).await, Value::Null);
        let distinct = json!([{"fact": 1, "kind": "held"}, {"fact": 2, "kind": "held"}]);
        check(&f, &parent, &child, distinct).await.unwrap();
    }

    #[tokio::test]
    async fn a8646a_the_record_survives_reopen() {
        let f = Fixture::running("sleep 30");
        let (parent, child) = pinned_child(&f).await;
        let drifted = json!([{"fact": 2, "kind": "drifted", "note": "built it"}]);
        check(&f, &parent, &child, drifted.clone()).await.unwrap();
        let f = f.reopen();
        assert_eq!(checks(&f, &child).await, drifted);
    }
}

fn slow_plan_git(dir: &Path, seconds: u32) -> Git {
    wrapped_git(
        dir,
        &format!(
            "if [ \"$1\" = rev-parse ] && [ \"$2\" = HEAD ]; then sleep {seconds}; fi\nexec \"$REAL\" \"$@\""
        ),
    )
}

#[tokio::test]
async fn sw10496b_a_slow_git_inside_the_spawn_bound_still_starts_the_agent() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = slow_plan_git(wrapper.path(), 2)
        .with_bound(std::time::Duration::from_secs(1))
        .with_spawn_bounds(
            std::time::Duration::from_secs(6),
            std::time::Duration::from_secs(9),
        );
    let f = Fixture::in_git_project("sleep 30", git);
    set_worktrees(&f, true, None).await;

    let node = f.spawn(None, None).await.unwrap();

    assert!(Path::new(&node.worktree().unwrap().path).is_dir());
}

#[tokio::test]
async fn sw10496b_git_past_the_spawn_bound_fails_cleanly() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = slow_plan_git(wrapper.path(), 3)
        .with_bound(std::time::Duration::from_secs(1))
        .with_spawn_bounds(
            std::time::Duration::from_secs(2),
            std::time::Duration::from_secs(4),
        );
    let f = Fixture::in_git_project("sleep 30", git);
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());

    let err = f.spawn(None, None).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    assert!(
        err.message.starts_with("worktree_failed"),
        "{}",
        err.message
    );
    assert!(f.tree().await.is_empty());
    assert_eq!(git_state(f.dir.path()), before);
    assert!(!f.dir.path().join(".roundup/worktrees/agent-1").exists());
}

#[tokio::test]
async fn sw10496b_slow_planning_then_a_busy_checkout_stays_within_the_call_bound() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = wrapped_git(
        wrapper.path(),
        "if [ \"$1\" = rev-parse ] && [ \"$2\" = HEAD ]; then sleep 1; fi\nif [ \"$1\" = worktree ] && [ \"$2\" = add ]; then\n\"$REAL\" \"$@\" || exit $?\nfor i in $(seq 1 100); do sleep 0.2; echo \"$i\" >> \"$3/.slow\"; done\nrm \"$3/.slow\"\nexit 0\nfi\nexec \"$REAL\" \"$@\"",
    )
    .with_bound(std::time::Duration::from_secs(1))
    .with_spawn_bounds(
        std::time::Duration::from_secs(3),
        std::time::Duration::from_secs(5),
    );
    let f = Fixture::in_git_project("sleep 30", git);
    set_worktrees(&f, true, None).await;
    let began = std::time::Instant::now();

    let outcome = f.spawn(None, None).await;

    let elapsed = began.elapsed();
    let err = outcome.unwrap_err();
    assert!(elapsed < std::time::Duration::from_secs(8), "{elapsed:?}");
    assert!(
        err.message.starts_with("worktree_failed"),
        "{}",
        err.message
    );
}

#[tokio::test]
#[ignore = "run by tp11049b_a_spawn_test_never_reaches_the_live_session"]
async fn tp11049b_inner_program_env() {
    let f = Fixture::running("env > \"$(dirname \"$0\")/env\"; sleep 30");
    f.spawn(None, None).await.unwrap();
    let env = until_file(&f.dir.path().join("env")).await;
    assert!(
        !env.lines().any(|line| line.starts_with("HC_SESSION=")),
        "the program saw the caller's session:\n{env}"
    );
}

#[test]
fn tp11049b_a_spawn_test_never_reaches_the_live_session() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "spawn::tp11049b_inner_program_env",
            "--include-ignored",
        ])
        .env("HC_SESSION", "roundup-dev")
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(
        out.status.success() && text.contains("1 passed"),
        "{text}{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

async fn spawn_relative_as(
    f: &Fixture,
    caller: &str,
    cwd: &str,
) -> Result<contracts::agent::RailNode, rpc::RpcError> {
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: caller.to_owned(),
        parent: None,
    };
    let params = json!({"cwd": cwd, "parent": null, "role": "job"});
    let node = f.agents.call(&ctx, "agent.spawn", params).await?;
    Ok(serde_json::from_value(node).unwrap())
}

async fn caller_in(f: &Fixture, folder: &Path) -> String {
    let params = json!({"cwd": folder.to_string_lossy(), "prompt": null, "parent": null});
    let node = f.call("agent.spawn", params).await.unwrap();
    serde_json::from_value::<contracts::agent::RailNode>(node)
        .unwrap()
        .base
        .id
}

#[tokio::test]
async fn sr11526a_a_dot_cwd_starts_the_child_in_the_callers_folder() {
    let f = Fixture::running("pwd > \"$(dirname \"$0\")/where.$$\"; sleep 30");
    let sub = f.dir.path().join("sub");
    std::fs::create_dir(&sub).unwrap();
    let caller = caller_in(&f, &sub).await;

    let child = spawn_relative_as(&f, &caller, ".").await.unwrap();

    assert_eq!(child.parent.as_deref(), Some(caller.as_str()));
    let want = sub.canonicalize().unwrap();
    let ran = f.tree().await.len();
    assert_eq!(ran, 2);
    until_holds_dir(&f, &want).await;
}

#[tokio::test]
async fn sr11526a_a_subfolder_cwd_is_read_from_the_callers_folder() {
    let f = Fixture::running("pwd > \"$(dirname \"$0\")/where.$$\"; sleep 30");
    let sub = f.dir.path().join("sub");
    std::fs::create_dir_all(sub.join("deep")).unwrap();
    std::fs::create_dir(f.dir.path().join("sibling")).unwrap();
    let caller = caller_in(&f, &sub).await;

    spawn_relative_as(&f, &caller, "deep").await.unwrap();
    spawn_relative_as(&f, &caller, "../sibling").await.unwrap();

    until_holds_dir(&f, &sub.join("deep").canonicalize().unwrap()).await;
    until_holds_dir(&f, &f.dir.path().join("sibling").canonicalize().unwrap()).await;
}

#[tokio::test]
async fn sr11526a_a_relative_cwd_that_leaves_the_project_is_refused_and_changes_nothing() {
    let f = Fixture::running("sleep 30");
    let caller = caller_in(&f, f.dir.path()).await;
    let before = f.tree().await.len();

    let err = spawn_relative_as(&f, &caller, "../..").await.unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
    assert_eq!(f.tree().await.len(), before);
}

#[tokio::test]
async fn sr11526b_a_refused_relative_cwd_names_what_it_was_read_against() {
    let f = Fixture::running("sleep 30");
    let caller = caller_in(&f, f.dir.path()).await;

    let err = spawn_relative_as(&f, &caller, "../..").await.unwrap_err();

    let base = f.dir.path().canonicalize().unwrap().display().to_string();
    let given = err.message.find("../..").unwrap();
    let read = err.message.find(&base).unwrap();
    assert!(given < read, "{}", err.message);
    let project = err.message.find("outside the project folder").unwrap();
    assert!(read < project, "{}", err.message);
    assert!(!err.message.contains("cwd / "), "{}", err.message);
}

async fn until_holds_dir(f: &Fixture, want: &Path) {
    let dir = f.dir.path().to_owned();
    let want = want.to_owned();
    crate::common::until_holds("a child ran in the folder", move || {
        std::fs::read_dir(&dir).unwrap().flatten().any(|entry| {
            entry.file_name().to_string_lossy().starts_with("where.")
                && std::fs::read_to_string(entry.path()).is_ok_and(|text| {
                    Path::new(text.trim())
                        .canonicalize()
                        .is_ok_and(|p| p == want)
                })
        })
    })
    .await;
}
