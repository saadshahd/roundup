use std::path::{Path, PathBuf};
use std::sync::Arc;

use contracts::Actor;
use contracts::agent::NodeKind;

use super::{Rail, Written};
use crate::store::tests::{running_agent, shared_over_temp_dir};
use crate::{AgentId, Observation};

fn blob(c: char) -> String {
    c.to_string().repeat(40)
}

fn write(
    rail: &Rail,
    id: &str,
    checkout: &str,
    path: &str,
    before: Option<char>,
    after: Option<char>,
) {
    let keeper = rail.changes_keeper(AgentId::parse(id).unwrap()).unwrap();
    let (before, after) = (before.map(blob), after.map(blob));
    rail.note_change(
        &keeper,
        &Written {
            repo: "/repo",
            checkout,
            path,
            before: before.as_deref(),
            after: after.as_deref(),
            too_large: false,
        },
    )
    .unwrap();
}

type Listed = Vec<(
    String,
    Vec<(String, Vec<String>, Option<char>, Option<char>)>,
)>;

fn listed(rail: &Rail, workstream: &str) -> Listed {
    let first = |side: Option<String>| side.and_then(|blob| blob.chars().next());
    rail.changes_record(workstream)
        .unwrap()
        .into_iter()
        .map(|file| {
            (
                format!("{}:{}", file.repo, file.path),
                file.parts
                    .into_iter()
                    .map(|part| {
                        (
                            part.checkout,
                            part.agents,
                            first(part.before),
                            first(part.after),
                        )
                    })
                    .collect(),
            )
        })
        .collect()
}

fn part(
    checkout: &str,
    agents: &[&str],
    before: Option<char>,
    after: Option<char>,
) -> (String, Vec<String>, Option<char>, Option<char>) {
    (
        checkout.into(),
        agents.iter().map(|a| (*a).to_owned()).collect(),
        before,
        after,
    )
}

fn seeded() -> (tempfile::TempDir, Rail) {
    let dir = tempfile::tempdir().unwrap();
    let rail = Rail::open(&dir.path().join("agents.db")).unwrap();
    rail.db
        .execute_batch(
            "INSERT INTO nodes (id,kind,name,ord) VALUES (1,'workstream','ws',0);
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (2,'agent','first',0,1);
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (3,'agent','second',1,1);
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (4,'agent','grandchild',0,2);
             INSERT INTO nodes (id,kind,name,ord) VALUES (5,'group','grp',1);
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (6,'agent','grouped',0,5);
             INSERT INTO nodes (id,kind,name,ord,parent,opening_prompt) VALUES (7,'agent','mode',2,NULL,'go');
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (8,'agent','modal',0,7);",
        )
        .unwrap();
    (dir, rail)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whc2a_every_turn_end_hands_off() {
    let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let ws = shared
        .rail()
        .insert(NodeKind::Workstream, "ws", None, None)
        .unwrap()
        .base
        .id;
    let working = running_agent(&shared, Some(&ws));
    let leaving = running_agent(&shared, Some(&ws));
    let moving = running_agent(&shared, Some(&ws));
    let signal = |id: &str, event: &str| {
        shared
            .observe(
                Actor::daemon(),
                id,
                "1",
                Observation::Signal(serde_json::json!({"hook_event_name": event, "prompt": "go"})),
            )
            .unwrap();
    };
    signal(&working, "UserPromptSubmit");
    write(
        &shared.rail(),
        &working,
        "/co",
        "a.rs",
        Some('1'),
        Some('2'),
    );
    write(
        &shared.rail(),
        &leaving,
        "/co",
        "b.rs",
        Some('1'),
        Some('2'),
    );
    write(&shared.rail(), &moving, "/co", "c.rs", Some('1'), Some('2'));
    assert!(listed(&shared.rail(), &ws).is_empty());

    signal(&working, "Stop");
    let after_turn = listed(&shared.rail(), &ws);
    assert_eq!(after_turn.len(), 1);
    assert!(after_turn[0].0.ends_with("a.rs"));

    shared.remove(Actor::user(), &leaving).await.unwrap();
    shared
        .rail()
        .move_node(AgentId::parse(&moving).unwrap(), None, 0)
        .unwrap();
    let names: Vec<String> = listed(&shared.rail(), &ws)
        .into_iter()
        .map(|f| f.0)
        .collect();
    assert_eq!(names.len(), 3, "{names:?}");

    let keeper = shared
        .rail()
        .changes_keeper(AgentId::parse(&ws).unwrap())
        .unwrap();
    let mut door = crate::tool_git::ToolGit {
        keeper: Some(keeper),
        changes: vec![crate::worktree::ChangeWrite {
            repo: PathBuf::from("/repo"),
            top: PathBuf::from("/co"),
            path: "d.rs".into(),
            before: Some(crate::worktree::Side {
                blob: blob('3'),
                stored: true,
            }),
            after: Some(crate::worktree::Side {
                blob: blob('4'),
                stored: true,
            }),
        }],
        ..Default::default()
    };
    crate::core::State::of(&shared).keep_writes(&ws, &mut door);
    assert_eq!(listed(&shared.rail(), &ws).len(), 4);
}

#[test]
fn whc2a_twenty_one_and_two_files_with_one_in_both_make_twenty_two() {
    let (_dir, rail) = seeded();
    for n in 0..21 {
        write(&rail, "2", "/co", &format!("f{n}.rs"), Some('1'), Some('2'));
    }
    write(&rail, "3", "/co", "f0.rs", Some('1'), Some('2'));
    write(&rail, "3", "/co", "extra.rs", Some('1'), Some('2'));
    assert!(listed(&rail, "1").is_empty());
    rail.hand_off(&["2".into(), "3".into()]).unwrap();
    assert_eq!(listed(&rail, "1").len(), 22);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn whc2a_every_turn_end_hands_off_as_done_error_stopped_or_continued() {
    let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let ws = shared
        .rail()
        .insert(NodeKind::Workstream, "ws", None, None)
        .unwrap()
        .base
        .id;
    let earlier = running_agent(&shared, Some(&ws));
    write(
        &shared.rail(),
        &earlier,
        "/co",
        "earlier.rs",
        Some('1'),
        Some('2'),
    );
    shared
        .rail()
        .hand_off(std::slice::from_ref(&earlier))
        .unwrap();
    write(
        &shared.rail(),
        &earlier,
        "/co",
        "now.rs",
        Some('1'),
        Some('2'),
    );
    let names = || -> Vec<String> {
        listed(&shared.rail(), &ws)
            .into_iter()
            .map(|f| f.0)
            .collect()
    };
    assert_eq!(names(), ["/repo:earlier.rs"]);

    let endings = [
        Observation::Failed("boom".into()),
        Observation::Exit { code: Some(1) },
        Observation::Stopped,
        Observation::Exit { code: Some(0) },
    ];
    for (n, ending) in endings.into_iter().enumerate() {
        let id = running_agent(&shared, Some(&ws));
        let file = format!("end{n}.rs");
        write(&shared.rail(), &id, "/co", &file, Some('1'), Some('2'));
        assert!(!names().iter().any(|f| f.ends_with(&file)));
        shared.observe(Actor::daemon(), &id, "1", ending).unwrap();
        assert!(names().iter().any(|f| f.ends_with(&file)), "{n}");
        assert!(names().iter().any(|f| f.ends_with("earlier.rs")));
    }
}

#[test]
fn whc2b_one_file_by_several_hands() {
    let (_dir, rail) = seeded();
    write(&rail, "2", "/co", "f.rs", Some('1'), Some('2'));
    rail.hand_off(&["2".into()]).unwrap();
    write(&rail, "2", "/co", "f.rs", Some('2'), Some('3'));
    rail.hand_off(&["2".into()]).unwrap();
    assert_eq!(
        listed(&rail, "1"),
        vec![(
            "/repo:f.rs".to_owned(),
            vec![part("/co", &["first"], Some('1'), Some('3'))]
        )]
    );
    let record = rail.changes_record("1").unwrap();
    assert!(!record[0].too_large);
    assert_eq!(record[0].parts[0].added, None);
    assert_eq!(record[0].parts[0].removed, None);
    rail.set_counts(&rail.uncounted().unwrap()[0], 4, 1)
        .unwrap();
    let record = rail.changes_record("1").unwrap();
    assert_eq!(
        (record[0].parts[0].added, record[0].parts[0].removed),
        (Some(4), Some(1))
    );

    write(&rail, "3", "/co", "f.rs", Some('3'), Some('4'));
    write(&rail, "3", "/other", "f.rs", Some('7'), Some('8'));
    rail.hand_off(&["3".into()]).unwrap();
    assert_eq!(
        listed(&rail, "1"),
        vec![(
            "/repo:f.rs".to_owned(),
            vec![
                part("/co", &["first", "second"], Some('1'), Some('4')),
                part("/other", &["second"], Some('7'), Some('8')),
            ]
        )]
    );

    write(&rail, "2", "/co", "same.rs", Some('5'), Some('6'));
    rail.hand_off(&["2".into()]).unwrap();
    write(&rail, "3", "/co", "same.rs", Some('6'), Some('5'));
    rail.hand_off(&["3".into()]).unwrap();
    write(&rail, "2", "/co", "old.rs", Some('1'), None);
    write(&rail, "2", "/co", "new.rs", None, Some('1'));
    rail.hand_off(&["2".into()]).unwrap();
    let names: Vec<String> = listed(&rail, "1").into_iter().map(|f| f.0).collect();
    assert_eq!(names, ["/repo:f.rs", "/repo:new.rs", "/repo:old.rs"]);
}

#[test]
fn whc2c_writes_go_to_the_workstream_they_were_made_in() {
    let (_dir, mut rail) = seeded();
    write(&rail, "4", "/co", "g.rs", Some('1'), Some('2'));
    rail.hand_off(&["4".into()]).unwrap();
    assert_eq!(listed(&rail, "1").len(), 1);
    for id in ["6", "8", "5", "7"] {
        assert!(
            rail.changes_keeper(AgentId::parse(id).unwrap()).is_none(),
            "{id}"
        );
    }

    write(&rail, "3", "/co", "out.rs", Some('1'), Some('2'));
    rail.move_node(AgentId::parse("3").unwrap(), None, 0)
        .unwrap();
    assert!(listed(&rail, "1").iter().any(|f| f.0.ends_with("out.rs")));
    assert!(rail.changes_keeper(AgentId::parse("3").unwrap()).is_none());

    rail.move_node(
        AgentId::parse("3").unwrap(),
        Some(AgentId::parse("1").unwrap()),
        0,
    )
    .unwrap();
    write(&rail, "3", "/co", "later.rs", Some('1'), Some('2'));
    rail.hand_off(&["3".into()]).unwrap();
    let names: Vec<String> = listed(&rail, "1").into_iter().map(|f| f.0).collect();
    assert_eq!(names, ["/repo:g.rs", "/repo:later.rs", "/repo:out.rs"]);
}

#[test]
fn whc2d_the_record_survives_restore_successor_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("agents.db");
    let rail = Rail::open(&db).unwrap();
    rail.db
        .execute_batch(
            "INSERT INTO nodes (id,kind,name,ord) VALUES (1,'workstream','ws',0);
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (2,'agent','first',0,1);
             INSERT INTO nodes (id,kind,name,ord,parent) VALUES (3,'agent','second',1,1);",
        )
        .unwrap();
    write(&rail, "2", "/co", "f.rs", Some('1'), Some('2'));
    rail.hand_off(&["2".into()]).unwrap();
    write(&rail, "3", "/co", "p.rs", Some('1'), Some('2'));
    let kept = listed(&rail, "1");
    drop(rail);

    let rail = Rail::open(&db).unwrap();
    rail.hand_off_pending().unwrap();
    let names: Vec<String> = listed(&rail, "1").into_iter().map(|f| f.0).collect();
    assert_eq!(names, ["/repo:f.rs", "/repo:p.rs"]);
    assert_eq!(listed(&rail, "1")[0], kept[0]);

    let mut rail = rail;
    let actor = Actor::user();
    rail.db
        .execute_batch(include_str!(
            "../../../storage/migrations/project/0027-rail-deletions.sql"
        ))
        .unwrap();
    rail.db
        .execute_batch(
            "CREATE TABLE deliverable_project (id TEXT); INSERT INTO deliverable_project VALUES ('p');",
        )
        .unwrap();
    let project: String = rail
        .db
        .query_row("SELECT id FROM deliverable_project", [], |r| r.get(0))
        .unwrap();
    let mut removal = contracts::agent::Removal::default();
    rail.remove_workstream(
        AgentId::parse("1").unwrap(),
        &mut removal,
        Some((&actor, "op")),
        |_, _| Ok::<_, super::StoreError>(()),
    )
    .unwrap();
    assert!(listed(&rail, "1").is_empty());
    let tx = rail.db.transaction().unwrap();
    Rail::restore_removal_in(
        &tx,
        &actor,
        &contracts::agent::DeletionParams {
            project,
            operation: "op".into(),
        },
    )
    .unwrap();
    tx.commit().unwrap();
    assert_eq!(listed(&rail, "1").len(), 2);
}

fn git(dir: &Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        done.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&done.stderr)
    );
}

#[test]
fn whc2e_earlier_rows_fill_once_from_what_is_left() {
    let tmp = tempfile::tempdir().unwrap();
    let base = std::fs::canonicalize(tmp.path()).unwrap();
    let project = base.join("project");
    std::fs::create_dir(&project).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    std::fs::write(project.join("f.txt"), "one\n").unwrap();
    git(&project, &["add", "."]);
    git(&project, &["commit", "-q", "-m", "start"]);
    let start = {
        let out = std::process::Command::new("git")
            .current_dir(&project)
            .args(["rev-parse", "HEAD"])
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };

    let present = base.join("present");
    let branch_only = base.join("branch-only");
    let neither = base.join("neither");
    for (dir, branch) in [(&present, "p"), (&branch_only, "b"), (&neither, "n")] {
        git(
            &project,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                branch,
                &dir.display().to_string(),
            ],
        );
        std::fs::write(dir.join("f.txt"), format!("two {branch}\n")).unwrap();
    }
    git(&branch_only, &["commit", "-qam", "edit"]);
    git(&neither, &["commit", "-qam", "edit"]);
    git(
        &project,
        &[
            "worktree",
            "remove",
            "--force",
            &branch_only.display().to_string(),
        ],
    );
    git(
        &project,
        &[
            "worktree",
            "remove",
            "--force",
            &neither.display().to_string(),
        ],
    );
    git(&project, &["branch", "-D", "n"]);

    let dir = tempfile::tempdir().unwrap();
    let mut rail = Rail::open(&dir.path().join("agents.db")).unwrap();
    rail.db
        .execute_batch("INSERT INTO nodes (id,kind,name,ord) VALUES (1,'workstream','ws',0)")
        .unwrap();
    for (id, top, branch) in [
        (2, &present, "p"),
        (3, &branch_only, "b"),
        (4, &neither, "n"),
    ] {
        rail.db
            .execute(
                "INSERT INTO nodes (id,kind,name,ord,parent,facts) VALUES (?1,'agent',?2,?1,1,?3)",
                rusqlite::params![
                    id,
                    format!("agent-{id}"),
                    serde_json::json!({
                        "edits": [top.join("f.txt").display().to_string()],
                        "starts": [[top.display().to_string(), start]],
                    })
                    .to_string(),
                ],
            )
            .unwrap();
        rail.set_worktree(
            AgentId::parse(&id.to_string()).unwrap(),
            &contracts::agent::Worktree {
                path: top.display().to_string(),
                branch: branch.into(),
                base: "main".into(),
                adopted: false,
            },
            None,
        )
        .unwrap();
    }

    let reads = crate::worktree::Git::from_env();
    crate::changes_fill::fill_earlier(&rail, &reads, &project).unwrap();
    let names: Vec<(String, Vec<String>)> = listed(&rail, "1")
        .into_iter()
        .map(|(file, parts)| (file, parts.into_iter().flat_map(|p| p.1).collect()))
        .collect();
    let mut agents: Vec<&str> = names
        .iter()
        .flat_map(|(_, a)| a.iter().map(String::as_str))
        .collect();
    agents.sort();
    assert_eq!(agents, ["agent-2", "agent-3"], "{names:?}");

    let again = listed(&rail, "1");
    crate::changes_fill::fill_earlier(&rail, &reads, &project).unwrap();
    assert_eq!(listed(&rail, "1"), again);
    let rows: i64 = rail
        .db
        .query_row("SELECT COUNT(*) FROM workstream_changes", [], |r| r.get(0))
        .unwrap();
    assert_eq!(rows, 2);

    let id = AgentId::parse("2").unwrap();
    assert!(crate::changes_fill::fill_agent(&rail, &reads, &project, id).is_ok());
    assert_eq!(listed(&rail, "1"), again);
    let _ = &mut rail;
}
