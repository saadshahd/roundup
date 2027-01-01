use contracts::agent::NodeKind;
use rpc::code;

use super::Rail;

fn looped(ids: [&str; 2]) -> Vec<contracts::agent::RailNode> {
    let [a, b] = ids;
    [(a, b), (b, a)]
        .map(|(id, parent)| {
            serde_json::from_value(serde_json::json!({
                "id": id, "kind": "agent", "name": id, "parent": parent, "order": 0,
                "status": null, "attempt": null, "status_revision": null, "terminal_id": null,
                "worktree": null, "can_resume": false, "channel": null, "work": null,
                "stray": [], "model": null, "effort": null
            }))
            .unwrap()
        })
        .into()
}

#[test]
fn ran1_a_looped_rail_ends_the_walks_of_a_move_and_a_removal() {
    let nodes = looped(["a", "b"]);
    assert!(super::is_within(&nodes, "a", "b"));
    assert!(!super::is_within(&nodes, "a", "elsewhere"));
    let mut below = Vec::new();
    crate::removal::collect_below(&nodes, "a", &mut below);
    assert_eq!(
        below.iter().map(|n| n.id.as_str()).collect::<Vec<_>>(),
        ["b"]
    );
}

fn rail() -> (tempfile::TempDir, Rail) {
    let dir = tempfile::tempdir().unwrap();
    let rail = Rail::open(&dir.path().join("agents.db")).unwrap();
    (dir, rail)
}

#[test]
fn amg12_the_rail_has_an_agent_still_being_prepared_until_it_is_removed() {
    let (_dir, mut rail) = rail();
    rail.reserve_closed("source", "hidden").unwrap();
    let id: i64 = rail
        .db
        .query_row("SELECT id FROM nodes WHERE kind='agent'", [], |row| {
            row.get(0)
        })
        .unwrap();
    let id = crate::AgentId::parse(&id.to_string()).unwrap();
    assert!(rail.node(id).is_err());
    assert!(rail.has(id).unwrap());
    rail.db
        .execute_batch("PRAGMA foreign_keys=OFF; DELETE FROM nodes;")
        .unwrap();
    assert!(!rail.has(id).unwrap());
}

#[test]
fn u2875c_each_reservation_write_rolls_back_without_a_partial_rail_entry() {
    for failure in [
        "CREATE TRIGGER fail AFTER INSERT ON nodes WHEN NEW.kind='workstream' BEGIN SELECT RAISE(ABORT,'interrupted Workstream write'); END;",
        "CREATE TRIGGER fail AFTER INSERT ON nodes WHEN NEW.kind='agent' BEGIN SELECT RAISE(ABORT,'interrupted Agent write'); END;",
        "CREATE TRIGGER fail AFTER INSERT ON closed_sources BEGIN SELECT RAISE(ABORT,'interrupted source write'); END;",
    ] {
        let (dir, mut rail) = rail();
        rail.db.execute_batch(failure).unwrap();
        assert!(rail.reserve_closed("failed", "hidden").is_err());
        assert!(rail.tree().unwrap().is_empty());
        rail.db.execute_batch("DROP TRIGGER fail").unwrap();
        drop(rail);
        let mut rail = Rail::open(&dir.path().join("agents.db")).unwrap();
        assert!(rail.tree().unwrap().is_empty());
        assert!(rail.closed_source("failed").unwrap().is_none());
        rail.reserve_closed("failed", "retry").unwrap();
    }
}

#[test]
fn u2875c_final_commit_failure_keeps_both_nodes_unpublished() {
    let (dir, mut rail) = rail();
    let (workstream, agent) = rail.reserve_closed("failed", "hidden").unwrap();
    rail.closed_copy("failed", b"opaque ownership").unwrap();
    rail.save_conversation(
        crate::rail::agent_id(&agent).unwrap(),
        "retained",
        "/project",
    )
    .unwrap();
    rail.db.execute_batch("PRAGMA foreign_keys=ON;
        CREATE TABLE commit_guard (source TEXT REFERENCES closed_sources(source) DEFERRABLE INITIALLY DEFERRED);
        CREATE TRIGGER fail AFTER UPDATE OF published ON closed_sources WHEN NEW.published=1
        BEGIN INSERT INTO commit_guard VALUES('absent'); END;").unwrap();
    assert!(rail.publish_closed("failed").is_err());
    assert!(rail.tree().unwrap().is_empty());
    assert!(
        rail.node(crate::rail::agent_id(&workstream).unwrap())
            .is_err()
    );
    assert!(
        rail.has_conversation(crate::rail::agent_id(&agent).unwrap())
            .is_err()
    );
    rail.db
        .execute_batch("DROP TRIGGER fail; DROP TABLE commit_guard;")
        .unwrap();
    drop(rail);
    let mut rail = Rail::open(&dir.path().join("agents.db")).unwrap();
    assert!(rail.tree().unwrap().is_empty());
    rail.publish_closed("failed").unwrap();
    assert_eq!(rail.tree().unwrap().len(), 2);
}

#[test]
fn u12630_published_source_ignores_other_pending_source() {
    let (_dir, mut rail) = rail();
    let (workstream, agent) = rail.reserve_closed("a", "A").unwrap();
    rail.closed_copy("a", b"opaque ownership").unwrap();
    rail.save_conversation(crate::rail::agent_id(&agent).unwrap(), "kept", "/project")
        .unwrap();
    rail.publish_closed("a").unwrap();
    rail.reserve_closed("b", "B").unwrap();
    assert_eq!(
        rail.closed_source_ready("a").unwrap(),
        Some((workstream, agent, true))
    );
    for source in ["b", "none"] {
        assert!(
            rail.closed_source_ready(source)
                .unwrap_err()
                .to_string()
                .contains("pending reconciliation")
        );
    }
}

#[test]
fn a2703a_rail_resolves_current_names_and_gone_agents() {
    let (_dir, mut rail) = rail();
    let node = rail.insert(NodeKind::Agent, "sad", None, None).unwrap();
    assert_eq!(
        rail.name(crate::rail::agent_id(&node.id).unwrap()).unwrap(),
        "sad"
    );
    rail.rename(crate::rail::agent_id(&node.id).unwrap(), "glad")
        .unwrap();
    assert_eq!(
        rail.name(crate::rail::agent_id(&node.id).unwrap()).unwrap(),
        "glad"
    );
    assert_eq!(rail.name_or_gone("7013").unwrap(), "an Agent that is gone");
    rail.db.execute_batch("DROP TABLE nodes").unwrap();
    assert_eq!(
        code_of(
            rail.name(crate::rail::agent_id(&node.id).unwrap())
                .unwrap_err()
        ),
        code::INTERNAL
    );
}

#[test]
fn r16_loaded_rail_keeps_complete_conversation_availability_in_tree_order() {
    let (_dir, mut rail) = rail();
    let first = rail
        .insert(NodeKind::Workstream, "first", None, None)
        .unwrap();
    let child = rail
        .insert(NodeKind::Agent, "child", Some(&first.id), None)
        .unwrap();
    let second = rail
        .insert(NodeKind::Workstream, "second", None, None)
        .unwrap();
    rail.db.execute("UPDATE nodes SET conversation_id = 'saved', conversation_cwd = '/project' WHERE id = ?", [&child.id]).unwrap();
    rail.db
        .execute(
            "UPDATE nodes SET conversation_id = 'partial' WHERE id = ?",
            [&second.id],
        )
        .unwrap();
    let tree = rail.tree().unwrap();
    assert_eq!(
        tree.iter()
            .map(|n| (n.id.as_str(), n.can_resume()))
            .collect::<Vec<_>>(),
        [
            (first.id.as_str(), false),
            (child.id.as_str(), true),
            (second.id.as_str(), false),
        ]
    );
    assert!(
        rail.node(crate::rail::agent_id(&child.id).unwrap())
            .unwrap()
            .can_resume()
    );
}

#[test]
fn a7_attempt_exhaustion_does_not_wrap_or_change_the_node() {
    let (_dir, mut rail) = rail();
    let node = rail
        .insert(NodeKind::Workstream, "workstream", None, None)
        .unwrap();
    rail.db
        .execute("UPDATE nodes SET attempt = ?", [i64::MAX])
        .unwrap();
    let before = rail.node(crate::rail::agent_id(&node.id).unwrap()).unwrap();
    assert_eq!(
        code_of(
            rail.allocate_attempt(crate::rail::agent_id(&node.id).unwrap())
                .unwrap_err()
        ),
        code::INTERNAL
    );
    assert_eq!(
        rail.node(crate::rail::agent_id(&node.id).unwrap()).unwrap(),
        before
    );
}

#[test]
fn a6_nothing_nests_under_an_agent() {
    let (_dir, mut rail) = rail();
    let group = rail.insert(NodeKind::Workstream, "g", None, None).unwrap();
    {
        let kind = NodeKind::Agent;
        let leaf = rail.insert(kind, "leaf", None, Some("1")).unwrap();
        let inserted = rail
            .insert(NodeKind::Workstream, "x", Some(&leaf.id), None)
            .unwrap_err();
        let moved = rail
            .move_node(
                crate::rail::agent_id(&group.id).unwrap(),
                Some(crate::rail::agent_id(&leaf.id).unwrap()),
                0,
            )
            .unwrap_err();
        assert_eq!(
            (code_of(inserted), code_of(moved)),
            (code::CONFLICT, code::CONFLICT),
            "{kind:?}"
        );
    }
}

#[test]
fn a6_rename_needs_the_exact_id() {
    let (_dir, mut rail) = rail();
    let group = rail.insert(NodeKind::Workstream, "g", None, None).unwrap();
    let err = crate::rail::agent_id(&format!("0{}", group.id)).unwrap_err();
    assert_eq!(code_of(err), code::NOT_FOUND);
    assert_eq!(rail.tree().unwrap()[0].name, "g");
}

#[test]
fn n5467b_obsolete_rail_records_are_refused_without_rewriting() {
    for (kind, parent) in [
        ("room", None),
        ("group", None),
        ("terminal", None),
        ("workstream", Some(1)),
    ] {
        let (dir, mut rail) = rail();
        rail.insert(NodeKind::Workstream, "kept", None, Some("9"))
            .unwrap();
        rail.db
            .execute(
                "UPDATE nodes SET kind=?,parent=? WHERE name='kept'",
                rusqlite::params![kind, parent],
            )
            .unwrap();
        drop(rail);
        let path = dir.path().join("agents.db");
        for _ in 0..2 {
            let error = match Rail::open(&path) {
                Ok(_) => panic!("obsolete Rail opened"),
                Err(error) => error.to_string(),
            };
            assert!(
                error.contains(dir.path().to_str().unwrap())
                    && error.contains("close roundup")
                    && error.contains("delete"),
                "{error}"
            );
            let kept: (String, Option<i64>, String) = rusqlite::Connection::open(&path)
                .unwrap()
                .query_row(
                    "SELECT kind,parent,terminal_id FROM nodes WHERE name='kept'",
                    [],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(kept, (kind.into(), parent, "9".into()));
        }
    }
}

#[test]
fn a8_reopening_unlinks_every_terminal_id() {
    let (dir, mut rail) = rail();
    rail.insert(NodeKind::Agent, "claude", None, Some("1"))
        .unwrap();
    rail.insert(NodeKind::Agent, "shell", None, Some("2"))
        .unwrap();
    drop(rail);

    let reopened = Rail::open(&dir.path().join("agents.db")).unwrap();
    let ids: Vec<_> = reopened
        .tree()
        .unwrap()
        .into_iter()
        .map(|n| n.terminal_id())
        .collect();
    assert_eq!(ids, [None, None]);
}

#[test]
fn a6_removing_a_node_closes_the_gap_among_its_siblings() {
    let (_dir, mut rail) = rail();
    let ids: Vec<_> = ["a", "b", "c"]
        .map(|name| {
            rail.insert(NodeKind::Workstream, name, None, None)
                .unwrap()
                .base
                .id
        })
        .into();
    rail.remove(crate::rail::agent_id(&ids[1]).unwrap())
        .unwrap();
    let tree = rail.tree().unwrap();
    let rest: Vec<_> = tree.iter().map(|n| (n.name.as_str(), n.order)).collect();
    assert_eq!(rest, [("a", 0), ("c", 1)]);
}

#[test]
fn a16_a_groups_delete_failing_after_a_successful_move_rolls_both_back() {
    let (_dir, mut rail) = rail();
    let group = rail.insert(NodeKind::Workstream, "g", None, None).unwrap();
    let child = rail
        .insert(NodeKind::Agent, "child", Some(&group.id), None)
        .unwrap();
    rail.db
        .execute_batch(
            "CREATE TRIGGER forbid_delete BEFORE DELETE ON nodes
             BEGIN SELECT RAISE(ABORT, 'delete forbidden'); END;",
        )
        .unwrap();

    let err = rail
        .remove(crate::rail::agent_id(&group.id).unwrap())
        .unwrap_err();

    assert_eq!(code_of(err), code::INTERNAL);
    let found = rail
        .node(crate::rail::agent_id(&child.id).unwrap())
        .unwrap();
    assert_eq!(found.parent.as_deref(), Some(group.id.as_str()));
}

#[test]
fn u6550c_placement_table_is_check_parent() {
    let table: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../apps/desktop/src/rail/placement.json"
    ))
    .unwrap();
    let make = |rail: &mut Rail, kind: NodeKind, name: &str| {
        let leaf = (kind == NodeKind::Agent).then_some("1");
        rail.insert(kind, name, None, leaf).unwrap().base.id
    };
    let kinds = [
        (NodeKind::Workstream, "workstream"),
        (NodeKind::Group, "group"),
        (NodeKind::Agent, "agent"),
    ];
    for (kind, name) in kinds {
        for (parent_kind, parent_name) in kinds {
            let (_dir, mut rail) = rail();
            let id = make(&mut rail, kind, "moved");
            let parent = make(&mut rail, parent_kind, "parent");
            let moved = rail
                .move_node(
                    crate::rail::agent_id(&id).unwrap(),
                    Some(crate::rail::agent_id(&parent).unwrap()),
                    0,
                )
                .is_ok();
            let rule = &table[name][parent_name];
            assert_eq!(
                moved,
                rule != &serde_json::Value::Bool(false),
                "{name} under {parent_name}"
            );
        }
    }
    let (_dir, mut rail) = rail();
    let workstream = make(&mut rail, NodeKind::Workstream, "holder");
    let group = make(&mut rail, NodeKind::Group, "inner");
    let moved = make(&mut rail, NodeKind::Workstream, "moved");
    rail.move_node(
        crate::rail::agent_id(&group).unwrap(),
        Some(crate::rail::agent_id(&workstream).unwrap()),
        0,
    )
    .unwrap();
    assert_eq!(table["workstream"]["group"], "chain");
    assert!(
        rail.move_node(
            crate::rail::agent_id(&moved).unwrap(),
            Some(crate::rail::agent_id(&group).unwrap()),
            0
        )
        .is_err()
    );
}

fn code_of(error: super::StoreError) -> i64 {
    rpc::RpcError::from(error).code
}

#[test]
fn dcl9_stored_node_with_unknown_kind_fails_instead_of_reading_as_an_agent() {
    let (_dir, mut rail) = rail();
    let node = rail.insert(NodeKind::Agent, "kept", None, None).unwrap();
    rail.db
        .execute("UPDATE nodes SET kind='room' WHERE id=?", [&node.id])
        .unwrap();
    assert!(rail.tree().is_err());
}

#[test]
fn mc13_an_agent_records_its_machine_across_a_reopen() {
    let (dir, mut rail) = rail();
    let new = |name, machine| super::NewAgent {
        name,
        machine,
        ..Default::default()
    };
    let remote = rail.insert_agent(new("remote", Some("build-box"))).unwrap();
    let local = rail.insert_agent(new("local", None)).unwrap();
    drop(rail);
    let rail = Rail::open(&dir.path().join("agents.db")).unwrap();
    let id = |id: &str| super::agent_id(id).unwrap();
    assert_eq!(
        rail.node(id(&remote.id)).unwrap().machine(),
        Some("build-box".to_owned())
    );
    assert_eq!(rail.node(id(&local.id)).unwrap().machine(), None);
}

#[test]
fn oc8734a_a_write_moves_the_revision_and_a_read_does_not() {
    let (_dir, mut rail) = rail();
    let start = rail.revision().unwrap();
    rail.tree().unwrap();
    assert_eq!(rail.revision().unwrap(), start);
    rail.insert(NodeKind::Workstream, "w", None, None).unwrap();
    let written = rail.revision().unwrap();
    assert_ne!(written, start);
    rail.tree().unwrap();
    assert_eq!(rail.revision().unwrap(), written);
}

#[test]
fn a10171e_the_tree_names_the_need_on_the_owner_node() {
    use contracts::agent::PrNeed;
    let (_dir, mut rail) = rail();
    let agent = rail
        .insert(NodeKind::Agent, "owner", None, None)
        .unwrap()
        .id
        .clone();
    let need = |rail: &Rail| {
        let nodes = rail.tree().unwrap();
        let node = nodes.iter().find(|node| node.id == agent).unwrap();
        node.agent().map(|a| (a.pr_need, a.pr_number))
    };
    assert_eq!(need(&rail), Some((None, None)));
    assert!(rail.keep_pr_needs([(agent.clone(), (PrNeed::Conflicts, 7))].into()));
    assert_eq!(need(&rail), Some((Some(PrNeed::Conflicts), Some(7))));
    assert!(rail.keep_pr_needs(Default::default()));
    assert_eq!(need(&rail), Some((None, None)));
}

#[test]
fn mc31_worktree_record_keeps_its_location() {
    use crate::worktree::WorktreeLocation;
    use contracts::agent::Worktree;
    let (dir, mut rail) = rail();
    let own = rail.insert(NodeKind::Agent, "own", None, None).unwrap();
    let elsewhere = rail
        .insert(NodeKind::Agent, "elsewhere", None, None)
        .unwrap();
    let record = |path: &str| Worktree {
        path: path.into(),
        branch: "b".into(),
        base: "main".into(),
        adopted: false,
    };
    let at = WorktreeLocation {
        machine: Some("m".into()),
        repo: "/home/m/.roundup/clones/p".into(),
    };
    rail.set_worktree(super::agent_id(&own.id).unwrap(), &record("/own"), None)
        .unwrap();
    rail.set_worktree(
        super::agent_id(&elsewhere.id).unwrap(),
        &record("/elsewhere"),
        Some(&at),
    )
    .unwrap();
    drop(rail);
    let mut rail = Rail::open(&dir.path().join("agents.db")).unwrap();
    let read = |rail: &Rail, id: &str| {
        rail.worktree_location(super::agent_id(id).unwrap())
            .unwrap()
    };
    assert_eq!(read(&rail, &own.id), None);
    assert_eq!(read(&rail, &elsewhere.id), Some(at));
    rail.set_worktree(
        super::agent_id(&elsewhere.id).unwrap(),
        &record("/elsewhere"),
        None,
    )
    .unwrap();
    assert_eq!(read(&rail, &elsewhere.id), None);
}

#[test]
fn mc89_row_keeps_its_id_and_name() {
    let (_dir, mut rail) = rail();
    let parent = rail.insert(NodeKind::Workstream, "w", None, None).unwrap();
    let node = rail
        .insert(NodeKind::Agent, "mover", Some(&parent.id), None)
        .unwrap();
    let id = super::agent_id(&node.id).unwrap();
    rail.save_conversation(id, "c", "/a/agent-1").unwrap();
    let moved = crate::worktree::Worktree {
        path: "/home/b/.roundup/clones/p-1/.roundup/worktrees/agent-1".into(),
        branch: "roundup/agent-1".into(),
        base: "main".into(),
        adopted: false,
        agent: None,
        location: Some(crate::worktree::WorktreeLocation {
            machine: Some("b".into()),
            repo: "/home/b/.roundup/clones/p-1".into(),
        }),
    };
    rail.move_to(id, Some("b"), &moved, "/home/b/x").unwrap();
    let after = rail.node(id).unwrap();
    assert_eq!(
        (after.id.as_str(), after.name.as_str()),
        (node.id.as_str(), "mover")
    );
    assert_eq!(after.parent, node.parent);
    assert_eq!(after.machine().as_deref(), Some("b"));
    assert_eq!(after.worktree().unwrap().path, moved.path.to_string_lossy());
    assert_eq!(rail.worktree_location(id).unwrap(), moved.location);
    assert_eq!(
        rail.conversation(id).unwrap(),
        Some(("c".into(), "/home/b/x".into()))
    );
}

#[test]
fn ms4_undelivered_prompts_reads_each_delivery_once() {
    let (_dir, rail) = rail();
    rail.db
        .execute_batch(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<2000)
             INSERT INTO instruction_revisions(agent,message,text) SELECT CAST(i AS TEXT),i,'t' FROM n;
             INSERT INTO instruction_deliveries(revision,attempt,text,state,cause)
             SELECT revision,'1','t',CASE WHEN revision<=40 THEN 'refused' ELSE 'submitted' END,
                    CASE WHEN revision<=40 THEN 'why' END
             FROM instruction_revisions;",
        )
        .unwrap();
    assert_eq!(rail.undelivered_prompts().unwrap().len(), 40);
    let steps = rail
        .db
        .prepare_cached(super::UNDELIVERED)
        .unwrap()
        .get_status(rusqlite::StatementStatus::VmStep);
    assert!(
        steps <= 20_000,
        "{steps} SQLite instructions for 2,000 deliveries"
    );
}

#[test]
fn a3195_reading_a_clean_queue_writes_nothing() {
    let (_dir, mut rail) = rail();
    rail.db.pragma_update(None, "query_only", true).unwrap();
    assert!(rail.queue_entries().unwrap().is_empty());
}

#[test]
fn whc1d_ignored_oversize_and_outside_writes_store_no_content() {
    use std::process::Command;

    let run = |dir: &std::path::Path, args: &[&str]| {
        let done = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}");
    };
    let tmp = tempfile::tempdir().unwrap();
    let project = std::fs::canonicalize(tmp.path()).unwrap().join("project");
    std::fs::create_dir(&project).unwrap();
    run(&project, &["init", "-q", "-b", "main"]);
    std::fs::write(project.join(".gitignore"), "skip.txt\n").unwrap();
    std::fs::write(project.join("skip.txt"), "ignored\n").unwrap();
    std::fs::write(project.join("big.bin"), vec![7u8; 4 * 1024 * 1024 + 1]).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let elsewhere = std::fs::canonicalize(outside.path()).unwrap();
    run(&elsewhere, &["init", "-q", "-b", "main"]);
    std::fs::write(elsewhere.join("far.txt"), "outside\n").unwrap();

    let reads = crate::worktree::Git::from_env();
    let at = |file: std::path::PathBuf| {
        reads.file_write(&project, &file.display().to_string(), None, &Vec::new())
    };
    assert!(at(project.join("skip.txt")).is_none());
    assert!(at(elsewhere.join("far.txt")).is_none());
    let big = at(project.join("big.bin")).unwrap();
    assert!(big.too_large());
    assert!(big.stored().is_empty());

    let (_dir, rail) = rail();
    rail.db
        .execute_batch(
            "INSERT INTO nodes (id,kind,name,ord) VALUES (1,'agent','root',0);
             INSERT INTO nodes (id,kind,name,ord) VALUES (2,'workstream','ws',1);
             INSERT INTO nodes (id,kind,name,ord,parent,opening_prompt) VALUES (3,'agent','mode',0,2,'go');
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (4,'agent','child',0,3);
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (5,'agent','hand',1,2);",
        )
        .unwrap();
    let keeper = |id: &str| rail.changes_keeper(crate::AgentId::parse(id).unwrap());
    assert!(keeper("1").is_none());
    assert!(keeper("4").is_none());
    assert!(keeper("5").is_some());
}
