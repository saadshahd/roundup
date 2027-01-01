use super::*;

#[tokio::test]
async fn g1_setting_defaults_off_and_survives_restart() {
    let f = Fixture::new();
    assert_eq!(
        project_get(&f).await.worktrees,
        Worktrees {
            on: false,
            check: None
        }
    );

    set_worktrees(&f, true, Some("just check")).await;

    let f = f.reopen();
    assert_eq!(
        project_get(&f).await.worktrees,
        Worktrees {
            on: true,
            check: Some("just check".into())
        }
    );
}

#[tokio::test]
async fn g1_empty_check_is_invalid_params() {
    let f = Fixture::new();

    let err = f
        .call("project.setWorktrees", json!({"on": true, "check": ""}))
        .await
        .unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
    assert_eq!(
        project_get(&f).await.worktrees,
        Worktrees {
            on: false,
            check: None
        }
    );
}

#[tokio::test]
async fn g1_off_leaves_spawn_as_a4_says() {
    let f = Fixture::running("sleep 30");

    let node = f.spawn(None, None).await.unwrap();

    assert_eq!(node.worktree(), None);
    assert_eq!(f.tree().await[0].worktree(), None);
}

#[tokio::test]
async fn g2_spawn_makes_branch_and_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let commit = git_output(f.dir.path(), &["rev-parse", "HEAD"])
        .trim()
        .to_owned();

    let node = f.spawn(None, None).await.unwrap();

    let worktree = node.worktree().expect("a Worktree");
    assert_eq!(worktree.branch, format!("roundup/agent-{}", node.id));
    assert_eq!(worktree.base, "main");
    assert_eq!(
        git_output(f.dir.path(), &["rev-parse", &worktree.branch])
            .trim()
            .to_owned(),
        commit,
        "the branch starts at the Project's current commit"
    );
    let path = PathBuf::from(&worktree.path);
    assert_eq!(
        path,
        f.dir
            .path()
            .join(".roundup/worktrees")
            .join(format!("agent-{}", node.id))
    );
    assert!(path.is_dir());
    assert!(
        git_output(f.dir.path(), &["branch", "--list", &worktree.branch])
            .contains(&worktree.branch)
    );
    assert!(
        git_output(f.dir.path(), &["worktree", "list"]).contains(path.to_string_lossy().as_ref())
    );
    assert_eq!(f.tree().await[0].worktree(), Some(worktree));
}

#[tokio::test]
async fn g2_base_is_the_branch_checked_out_not_always_main() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    git_output(f.dir.path(), &["checkout", "-q", "-b", "feature"]);
    set_worktrees(&f, true, None).await;

    let node = f.spawn(None, None).await.unwrap();

    assert_eq!(node.worktree().unwrap().base, "feature");
}

#[tokio::test]
async fn g2_exclude_worktrees_is_added_once() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let exclude = f.dir.path().join(".git/info/exclude");
    let count = |text: &str| {
        text.lines()
            .filter(|line| line.trim() == ".roundup/")
            .count()
    };

    f.spawn(None, None).await.unwrap();
    assert_eq!(count(&std::fs::read_to_string(&exclude).unwrap()), 1);

    f.spawn(None, None).await.unwrap();
    assert_eq!(count(&std::fs::read_to_string(&exclude).unwrap()), 1);
}

#[tokio::test]
async fn g2_an_unreadable_exclude_is_left_unchanged() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let exclude = f.dir.path().join(".git/info/exclude");
    std::fs::write(&exclude, [0xff, 0xfe, b'\n']).unwrap();

    let err = f.spawn(None, None).await.unwrap_err();

    assert!(err.message.contains("worktree_failed"), "{}", err.message);
    assert_eq!(std::fs::read(&exclude).unwrap(), [0xff, 0xfe, b'\n']);
}

#[tokio::test]
async fn g2_a_project_whose_git_is_a_file_gets_the_exclude_line_in_the_real_git_dir() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let elsewhere = tempfile::tempdir().unwrap();
    let git_dir = elsewhere.path().join("gitdir");
    std::fs::rename(f.dir.path().join(".git"), &git_dir).unwrap();
    std::fs::write(
        f.dir.path().join(".git"),
        format!("gitdir: {}\n", git_dir.display()),
    )
    .unwrap();

    f.spawn(None, None).await.unwrap();

    let exclude = std::fs::read_to_string(git_dir.join("info/exclude")).unwrap();
    assert!(exclude.lines().any(|line| line.trim() == ".roundup/"));
}

#[tokio::test]
async fn g2_cwd_outside_project_is_invalid_params() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let outside = tempfile::tempdir().unwrap();
    let before = git_state(f.dir.path());

    let err = spawn_in(&f, outside.path(), None).await.unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message.contains("outside the project folder"),
        "{}",
        err.message
    );
    assert!(f.tree().await.is_empty());
    assert_eq!(git_state(f.dir.path()), before);
}

#[tokio::test]
async fn cw1_a_child_starts_in_the_callers_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let parent = spawn_in(&f, f.dir.path(), None).await.unwrap();
    let home = std::path::PathBuf::from(parent.worktree().unwrap().path);

    let child = spawn_in(&f, &home, None).await.unwrap();

    let made = std::path::PathBuf::from(child.worktree().unwrap().path);
    assert_ne!(made, home);
    assert!(made.is_dir());
}

#[tokio::test]
async fn cw1_an_outside_cwd_names_the_project_folder() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    spawn_in(&f, f.dir.path(), None).await.unwrap();
    let outside = tempfile::tempdir().unwrap();

    let err = spawn_in(&f, outside.path(), None).await.unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message.contains("outside the project folder")
            && err
                .message
                .contains(&f.dir.path().canonicalize().unwrap().display().to_string()),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn g2_start_failure_after_provisioning_leaves_no_branch_no_directory() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());
    std::fs::remove_file(f.dir.path().join(".roundup/rup")).unwrap();

    let err = f.spawn(None, None).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    assert!(f.tree().await.is_empty());
    assert_eq!(git_state(f.dir.path()), before);
}

#[tokio::test]
async fn g2_exclude_failure_undoes_branch_and_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let exclude = f.dir.path().join(".git/info/exclude");
    std::fs::set_permissions(&exclude, std::fs::Permissions::from_mode(0o444)).unwrap();
    let before = git_state(f.dir.path());

    let err = f.spawn(None, None).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    assert!(
        err.message.starts_with("worktree_failed: "),
        "{}",
        err.message
    );
    assert!(f.tree().await.is_empty());
    assert_eq!(git_state(f.dir.path()), before);
}

#[tokio::test]
async fn g2_two_spawns_have_different_cwds() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    async fn cwd_of(f: &Fixture, node: &RailNode) -> String {
        f.terminals
            .list()
            .await
            .into_iter()
            .find(|t| Some(&t.id) == node.terminal_id().as_ref())
            .unwrap()
            .cwd
    }

    let a = f.spawn(None, None).await.unwrap();
    let b = f.spawn(None, None).await.unwrap();

    assert_ne!(cwd_of(&f, &a).await, cwd_of(&f, &b).await);
    assert_ne!(a.worktree().unwrap().path, b.worktree().unwrap().path);
}

#[tokio::test]
async fn g2_two_start_doors_have_different_cwds() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let g1 = f.workstream("g1", None).await;
    let g2 = f.workstream("g2", None).await;
    async fn cwd_of(f: &Fixture, node: &RailNode) -> String {
        f.terminals
            .list()
            .await
            .into_iter()
            .find(|t| Some(&t.id) == node.terminal_id().as_ref())
            .unwrap()
            .cwd
    }

    let a = start_door(&f, &g1).await.unwrap();
    let b = start_door(&f, &g2).await.unwrap();

    assert_ne!(cwd_of(&f, &a).await, cwd_of(&f, &b).await);
    assert_ne!(a.worktree().unwrap().path, b.worktree().unwrap().path);
}

#[tokio::test]
async fn g2_subfolder_cwd_maps_into_the_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let sub = f.dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("keep.txt"), "x").unwrap();
    git_output(f.dir.path(), &["add", "sub/keep.txt"]);
    git_output(f.dir.path(), &["commit", "-q", "-m", "add sub"]);

    let node = spawn_in(&f, &sub, None).await.unwrap();

    let worktree_path = PathBuf::from(&node.worktree().unwrap().path);
    let cwd = f
        .terminals
        .list()
        .await
        .into_iter()
        .find(|t| Some(&t.id) == node.terminal_id().as_ref())
        .unwrap()
        .cwd;
    assert_eq!(cwd, worktree_path.join("sub").to_string_lossy());
    assert!(Path::new(&cwd).is_dir());
}

#[tokio::test]
async fn g2_failure_leaves_no_branch_no_directory_no_node() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", failing_git(wrapper.path()));
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());

    let err = f.spawn(None, None).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    assert_eq!(err.message, "worktree_failed: fake failure");
    assert!(f.tree().await.is_empty());
    assert_eq!(git_state(f.dir.path()), before);
    assert!(!f.dir.path().join(".roundup/worktrees").exists());
}

#[tokio::test]
async fn g2a_a_checkout_slower_than_the_app_bound_still_starts_the_agent() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = wrapped_git(
        wrapper.path(),
        "if [ \"$1\" = worktree ] && [ \"$2\" = add ]; then\n\"$REAL\" \"$@\" || exit $?\nfor i in 1 2 3 4 5 6; do sleep 0.5; echo \"$i\" >> \"$3/.slow\"; done\nrm \"$3/.slow\"\nexit 0\nfi\nexec \"$REAL\" \"$@\"",
    )
    .with_bound(std::time::Duration::from_secs(2));
    let f = Fixture::in_git_project("sleep 30", git);
    set_worktrees(&f, true, None).await;

    let node = f.spawn(None, None).await.unwrap();

    let path = node.worktree().unwrap().path;
    assert!(Path::new(&path).join("README.md").is_file(), "{path}");
}

fn interrupted_checkout_git(dir: &Path, extra: &str) -> Git {
    wrapped_git(
        dir,
        &format!(
            "if [ \"$1\" = worktree ] && [ \"$2\" = add ]; then\n\"$REAL\" \"$@\" || exit $?\ngitdir=$(\"$REAL\" -C \"$3\" rev-parse --absolute-git-dir)\nrm \"$gitdir/index\"\necho initializing > \"$gitdir/locked\"\n(cd \"$3\" && {extra})\necho killed >&2\nexit 1\nfi\nexec \"$REAL\" \"$@\""
        ),
    )
}

#[tokio::test]
async fn g2b_a_checkout_cut_short_leaves_no_row_folder_branch_or_ref() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", interrupted_checkout_git(wrapper.path(), "true"));
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());

    f.spawn(None, None).await.unwrap_err();

    assert!(f.tree().await.is_empty());
    assert_eq!(git_state(f.dir.path()), before);
    assert!(!f.dir.path().join(".roundup/worktrees/agent-1").exists());
    assert_eq!(
        git_output(f.dir.path(), &["for-each-ref", "refs/roundup/provisioning"]),
        ""
    );
}

#[tokio::test]
async fn g2b_a_checkout_cut_short_with_a_file_not_from_the_commit_is_kept() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project(
        "sleep 30",
        interrupted_checkout_git(wrapper.path(), "echo mine > notes.txt"),
    );
    set_worktrees(&f, true, None).await;

    f.spawn(None, None).await.unwrap_err();

    let folder = f.dir.path().join(".roundup/worktrees/agent-1");
    assert_eq!(
        std::fs::read_to_string(folder.join("notes.txt")).unwrap(),
        "mine\n"
    );
    assert_ne!(
        git_output(f.dir.path(), &["branch", "--list", "roundup/agent-1"]),
        ""
    );
}

fn half_made_git(dir: &Path, damage: &str) -> Git {
    wrapped_git(
        dir,
        &format!(
            "if [ \"$1\" = worktree ] && [ \"$2\" = add ]; then\n\"$REAL\" \"$@\" || exit $?\ngitdir=$(\"$REAL\" -C \"$3\" rev-parse --absolute-git-dir)\n{damage}\nexit 0\nfi\nexec \"$REAL\" \"$@\""
        ),
    )
}

async fn assert_spawn_rolled_back(f: &Fixture, before: (String, String)) {
    let err = f.spawn(None, None).await.unwrap_err();
    assert!(
        err.message.starts_with("worktree_failed"),
        "{}",
        err.message
    );
    let t = f.tree().await;
    assert!(t.is_empty(), "{t:?} {}", err.message);
    assert_eq!(git_state(f.dir.path()), before);
    assert!(!f.dir.path().join(".roundup/worktrees/agent-1").exists());
    assert_eq!(
        git_output(f.dir.path(), &["for-each-ref", "refs/roundup/provisioning"]),
        ""
    );
}

#[tokio::test]
async fn hw11347_a_worktree_with_no_index_after_add_fails_the_spawn() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = half_made_git(
        wrapper.path(),
        "rm \"$gitdir/index\"\n: > \"$gitdir/index.lock\"\necho initializing > \"$gitdir/locked\"",
    );
    let f = Fixture::in_git_project("sleep 30", git);
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());

    assert_spawn_rolled_back(&f, before).await;
}

#[tokio::test]
async fn hw11347_a_worktree_missing_tracked_files_after_add_fails_the_spawn() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = half_made_git(wrapper.path(), "rm \"$3/README.md\"");
    let f = Fixture::in_git_project("sleep 30", git);
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());

    assert_spawn_rolled_back(&f, before).await;
}

#[tokio::test]
async fn hw11347_a_whole_worktree_still_starts_the_agent() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", half_made_git(wrapper.path(), "true"));
    set_worktrees(&f, true, None).await;

    let node = f.spawn(None, None).await.unwrap();

    let path = node.worktree().unwrap().path;
    assert!(Path::new(&path).join("README.md").is_file(), "{path}");
}

#[tokio::test]
async fn g2_failed_call_emits_no_event() {
    let wrapper = tempfile::tempdir().unwrap();
    let mut f = Fixture::in_git_project("sleep 30", failing_git(wrapper.path()));
    set_worktrees(&f, true, None).await;

    f.spawn(None, None).await.unwrap_err();

    assert_eq!(f.changed(), 2, "the starting row, then its rollback");
}

#[tokio::test]
async fn g2_failed_start_door_leaves_a_stopped_workstream() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", failing_git(wrapper.path()));
    set_worktrees(&f, true, None).await;
    let workstream = f.workstream("team", None).await;
    let before = git_state(f.dir.path());

    let err = start_door(&f, &workstream).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    let tree = f.tree().await;
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].kind(), NodeKind::Workstream);
    assert!(tree[0].terminal_id().is_none());
    assert_eq!(tree[0].worktree(), None);
    assert_eq!(git_state(f.dir.path()), before);
}

#[tokio::test]
async fn g2_failed_start_door_leaves_children_where_they_were() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", failing_git(wrapper.path()));
    let workstream = f.workstream("team", None).await;
    let child = f.spawn(Some(&workstream), None).await.unwrap().base.id;
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());

    let err = start_door(&f, &workstream).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    let tree = f.tree().await;
    let group_node = tree.iter().find(|node| node.id == workstream).unwrap();
    assert_eq!(group_node.kind(), NodeKind::Workstream);
    assert!(group_node.terminal_id().is_none());
    let child_node = tree.iter().find(|node| node.id == child).unwrap();
    assert_eq!(child_node.parent.as_deref(), Some(workstream.as_str()));
    assert_eq!(git_state(f.dir.path()), before);
}

#[tokio::test]
async fn g2_not_a_git_project_no_base_and_cwd_not_in_worktree() {
    {
        let f = Fixture::in_git_project("sleep 30", Git::from_env());
        set_worktrees(&f, true, None).await;
        std::fs::remove_dir_all(f.dir.path().join(".git")).unwrap();

        let err = f.spawn(None, None).await.unwrap_err();

        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(
            err.message.starts_with("not_a_git_project: "),
            "{}",
            err.message
        );
        assert!(f.tree().await.is_empty());
    }

    {
        let f = Fixture::in_git_project("sleep 30", Git::from_env());
        set_worktrees(&f, true, None).await;
        std::fs::remove_dir_all(f.dir.path().join(".git")).unwrap();
        git_output(f.dir.path(), &["init", "-q", "-b", "main"]);

        let err = f.spawn(None, None).await.unwrap_err();

        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(
            err.message.starts_with("not_a_git_project: "),
            "{}",
            err.message
        );
        assert!(f.tree().await.is_empty());
    }

    {
        let f = Fixture::in_git_project("sleep 30", Git::from_env());
        set_worktrees(&f, true, None).await;
        let commit = git_output(f.dir.path(), &["rev-parse", "HEAD"])
            .trim()
            .to_owned();
        git_output(f.dir.path(), &["checkout", "-q", "--detach", &commit]);

        let err = f.spawn(None, None).await.unwrap_err();

        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.starts_with("no_base: "), "{}", err.message);
        assert!(f.tree().await.is_empty());
    }

    {
        let f = Fixture::in_git_project("sleep 30", Git::from_env());
        set_worktrees(&f, true, None).await;
        let sub = f.dir.path().join("untracked");
        std::fs::create_dir_all(&sub).unwrap();
        let before = git_state(f.dir.path());

        let err = spawn_in(&f, &sub, None).await.unwrap_err();

        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(
            err.message.starts_with("cwd_not_in_worktree: "),
            "{}",
            err.message
        );
        assert!(f.tree().await.is_empty());
        assert_eq!(git_state(f.dir.path()), before);
    }
}

#[tokio::test]
async fn g2_terminal_gets_no_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());

    let workstream = f.workstream("team", None).await;
    f.call("terminal.open", json!({"workstream": workstream}))
        .await
        .unwrap();

    assert!(f.tree().await.iter().all(|node| node.worktree().is_none()));
    assert_eq!(git_state(f.dir.path()), before);
}

#[tokio::test]
async fn g2_start_failure_of_start_door_leaves_a_stopped_workstream() {
    let mut f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let workstream = f.workstream("team", None).await;
    let before = git_state(f.dir.path());
    f.changed();
    std::fs::remove_file(f.dir.path().join(".roundup/rup")).unwrap();

    let err = start_door(&f, &workstream).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    let tree = f.tree().await;
    assert_eq!(tree.len(), 1);
    assert_eq!(tree[0].kind(), NodeKind::Workstream);
    assert!(tree[0].terminal_id().is_none());
    assert_eq!(tree[0].worktree(), None);
    assert_eq!(git_state(f.dir.path()), before);
    assert_eq!(f.changed(), 2, "the starting row, then its rollback");
}

#[tokio::test]
async fn g2_a_record_failure_after_provisioning_leaves_no_branch_no_directory() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let before = git_state(f.dir.path());
    rusqlite::Connection::open(f.dir.path().join(".roundup/agents.db"))
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER refuse_ready BEFORE UPDATE OF worktree_state ON nodes
             WHEN NEW.worktree_state = 'ready' BEGIN SELECT RAISE(ABORT, 'refused'); END;",
        )
        .unwrap();

    let err = f.spawn(None, None).await.unwrap_err();

    assert_eq!(err.code, code::INTERNAL);
    assert!(f.tree().await.is_empty());
    assert_eq!(git_state(f.dir.path()), before);
}

#[tokio::test]
async fn g2_concurrent_provisions_never_run_two_git_commands_at_once() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let git = exclusive_git(wrapper.path());

    let made: Vec<_> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..4)
            .map(|n| {
                let (git, project) = (&git, f.dir.path());
                scope.spawn(move || {
                    let plan = git.plan(project, &format!("agent-{n}"))?;
                    git.provision(project, &plan)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut paths: Vec<_> = made.into_iter().map(|w| w.unwrap().path).collect();
    paths.sort();
    paths.dedup();
    assert_eq!(paths.len(), 4);
}

#[tokio::test]
async fn g2_spawn_at_the_project_root_runs_in_the_worktree_root() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;

    let node = f.spawn(None, None).await.unwrap();

    let cwd = f
        .terminals
        .list()
        .await
        .into_iter()
        .find(|t| Some(&t.id) == node.terminal_id().as_ref())
        .unwrap()
        .cwd;
    assert_eq!(
        std::fs::canonicalize(cwd).unwrap(),
        std::fs::canonicalize(node.worktree().unwrap().path).unwrap()
    );
}

pub(super) async fn spawn_on(f: &Fixture, branch: &str) -> RailNode {
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let params = json!({"cwd": cwd, "worktree": {"branch": branch}});
    serde_json::from_value(f.call("agent.spawn", params).await.unwrap()).unwrap()
}

#[tokio::test]
async fn hu8_spawn_with_a_branch_makes_a_worktree_whatever_the_setting() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    assert!(!project_get(&f).await.worktrees.on);

    let node = spawn_on(&f, "step-1").await;

    let worktree = node.worktree().expect("a Worktree");
    assert_eq!(worktree.branch, "step-1");
    assert!(!worktree.adopted);
    let path = PathBuf::from(&worktree.path);
    assert!(path.is_dir());
    assert!(
        git_output(f.dir.path(), &["worktree", "list"]).contains(path.to_string_lossy().as_ref())
    );
    assert!(git_output(f.dir.path(), &["branch", "--list", "step-1"]).contains("step-1"));
    assert!(!project_get(&f).await.worktrees.on, "the setting stays off");
}

#[tokio::test]
async fn hu8_a_second_spawn_reuses_the_branch_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());

    let first = spawn_on(&f, "step-1").await;
    let second = spawn_on(&f, "step-1").await;

    assert_ne!(first.id, second.id);
    assert_eq!(
        first.worktree().map(|w| (w.path.clone(), w.branch.clone())),
        second
            .worktree()
            .map(|w| (w.path.clone(), w.branch.clone()))
    );
    assert_eq!(
        git_output(f.dir.path(), &["branch", "--list", "step-1"])
            .lines()
            .count(),
        1
    );
}

#[tokio::test]
async fn hu8_spawn_on_an_existing_unchecked_out_branch_makes_a_worktree_on_it() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    git_output(f.dir.path(), &["branch", "kept"]);
    let tip = git_output(f.dir.path(), &["rev-parse", "kept"]);

    let node = spawn_on(&f, "kept").await;

    let worktree = node.worktree().expect("a Worktree");
    assert_eq!(worktree.branch, "kept");
    assert!(PathBuf::from(&worktree.path).is_dir());
    assert_eq!(git_output(f.dir.path(), &["rev-parse", "kept"]), tip);
}

#[tokio::test]
async fn hu8_spawn_on_a_branch_another_checkout_holds_fails_naming_it() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let held = git_output(f.dir.path(), &["symbolic-ref", "--short", "HEAD"])
        .trim()
        .to_owned();
    let before = git_output(f.dir.path(), &["worktree", "list"]);
    let cwd = f.dir.path().to_string_lossy().into_owned();

    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "worktree": {"branch": held}}),
        )
        .await
        .unwrap_err();

    assert!(format!("{err:?}").contains(&held));
    assert_eq!(git_output(f.dir.path(), &["worktree", "list"]), before);
    assert_eq!(
        git_output(f.dir.path(), &["symbolic-ref", "--short", "HEAD"]).trim(),
        held
    );
}

#[tokio::test]
async fn je10771b_spawn_adopts_the_worktree_of_a_gone_agent() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let elsewhere = tempfile::tempdir().unwrap();
    let gone = elsewhere.path().join("gone");
    git_output(
        f.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "lost",
            &gone.to_string_lossy(),
        ],
    );
    git_output(&gone, &["commit", "-q", "--allow-empty", "-m", "unpushed"]);
    let head = git_output(&gone, &["rev-parse", "HEAD"]);

    let node = spawn_on(&f, "lost").await;

    let worktree = node.worktree().expect("a Worktree");
    assert_eq!(worktree.branch, "lost");
    assert_eq!(
        std::fs::canonicalize(&worktree.path).unwrap(),
        std::fs::canonicalize(&gone).unwrap()
    );
    assert_eq!(git_output(&gone, &["rev-parse", "HEAD"]), head);
    assert_eq!(git_output(f.dir.path(), &["rev-parse", "lost"]), head);
}

#[tokio::test]
async fn je10771b_a_branch_held_by_a_live_agent_is_still_checked_out() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let first = spawn_on(&f, "step-1").await;

    let second = spawn_on(&f, "step-1").await;

    assert_eq!(
        second.worktree().map(|w| w.path.clone()),
        first.worktree().map(|w| w.path.clone())
    );
    assert!(second.worktree().unwrap().adopted);
    let held = git_output(f.dir.path(), &["symbolic-ref", "--short", "HEAD"])
        .trim()
        .to_owned();
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "worktree": {"branch": held}}),
        )
        .await
        .unwrap_err();
    assert!(format!("{err:?}").contains("branch_checked_out"), "{err:?}");
}

fn commit_file(dir: &Path, name: &str) {
    std::fs::write(dir.join(name), name).unwrap();
    git_output(dir, &["add", name]);
    git_output(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            name,
        ],
    );
}

#[tokio::test]
async fn swb11068a_a_new_branch_is_cut_from_the_default_branch_not_the_callers() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    git_output(
        f.dir.path(),
        &["checkout", "-q", "-b", "hand/board-tab-back"],
    );
    commit_file(f.dir.path(), "strangers.txt");
    let main = git_output(f.dir.path(), &["rev-parse", "main"]);

    let node = spawn_on(&f, "audit-1").await;

    assert_eq!(node.worktree().unwrap().base, "main");
    assert_eq!(git_output(f.dir.path(), &["rev-parse", "audit-1"]), main);
    assert_eq!(git_output(f.dir.path(), &["log", "main..audit-1"]), "");
    assert_eq!(
        git_output(f.dir.path(), &["symbolic-ref", "--short", "HEAD"]).trim(),
        "hand/board-tab-back"
    );
    assert!(f.dir.path().join("strangers.txt").is_file());
    assert!(
        !PathBuf::from(node.worktree().unwrap().path)
            .join("strangers.txt")
            .exists()
    );
}

#[tokio::test]
async fn swb11068a_a_named_base_is_used_and_an_unknown_one_fails_cleanly() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    git_output(
        f.dir.path(),
        &["checkout", "-q", "-b", "hand/board-tab-back"],
    );
    commit_file(f.dir.path(), "strangers.txt");
    let tip = git_output(f.dir.path(), &["rev-parse", "HEAD"]);
    let cwd = f.dir.path().to_string_lossy().into_owned();

    let node: RailNode = serde_json::from_value(
        f.call(
            "agent.spawn",
            json!({"cwd": cwd, "worktree": {"branch": "audit-2", "base": "hand/board-tab-back"}}),
        )
        .await
        .unwrap(),
    )
    .unwrap();
    assert_eq!(git_output(f.dir.path(), &["rev-parse", "audit-2"]), tip);
    assert_eq!(node.worktree().unwrap().base, "hand/board-tab-back");

    let worktrees = git_output(f.dir.path(), &["worktree", "list"]);
    let rows = f.tree().await.len();
    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "worktree": {"branch": "audit-3", "base": "no-such-ref"}}),
        )
        .await
        .unwrap_err();
    assert!(format!("{err:?}").contains("no-such-ref"));
    assert_eq!(git_output(f.dir.path(), &["worktree", "list"]), worktrees);
    assert_eq!(
        git_output(f.dir.path(), &["branch", "--list", "audit-3"]),
        ""
    );
    assert_eq!(f.tree().await.len(), rows);
}

#[tokio::test]
async fn swb13494_an_unknown_base_names_the_project_and_offers_leaving_it_out() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let worktrees = git_output(f.dir.path(), &["worktree", "list"]);
    let rows = f.tree().await.len();

    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "worktree": {"branch": "repair-input-2", "base": "repairs-whole"}}),
        )
        .await
        .unwrap_err();

    let text = format!("{err:?}");
    assert!(text.contains("unknown_base: repairs-whole"));
    assert!(text.contains(&cwd));
    assert!(text.contains("leave base out"));
    assert_eq!(git_output(f.dir.path(), &["worktree", "list"]), worktrees);
    assert_eq!(
        git_output(f.dir.path(), &["branch", "--list", "repair-input-2"]),
        ""
    );
    assert_eq!(f.tree().await.len(), rows);
}

#[tokio::test]
async fn cw4_an_agent_spawn_without_cwd_starts_in_the_callers_folder() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    set_worktrees(&f, true, None).await;
    let parent = spawn_in(&f, f.dir.path(), None).await.unwrap();
    let home = std::path::PathBuf::from(parent.worktree().unwrap().path);
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: parent.base.id.clone(),
        parent: None,
    };
    let params = json!({
        "role": "job",
        "order": {"kind": "work", "ask": "ask", "limits": []},
    });

    let node = rpc::Module::call(&f.agents, &ctx, "agent.spawn", params)
        .await
        .unwrap();

    let child: RailNode = serde_json::from_value(node).unwrap();
    let made = std::path::PathBuf::from(child.worktree().unwrap().path);
    assert_ne!(made, home);
    assert!(made.is_dir());
}

#[tokio::test]
async fn cw4_a_user_spawn_without_cwd_names_the_project_folder() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());

    let err = f
        .call("agent.spawn", json!({"prompt": null, "parent": null}))
        .await
        .unwrap_err();

    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message.contains("cwd is required")
            && err.message.contains(&f.dir.path().display().to_string()),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn hu135a_a_spawn_adopting_an_ended_agents_folder_races_its_release_without_losing_it() {
    for _ in 0..200 {
        let f = Fixture::in_git_project("sleep 30", Git::from_env());
        let first = spawn_on(&f, "race-1").await;
        let terminal = first.terminal_id().expect("a started Terminal");
        f.terminals.kill(&terminal).await.unwrap();

        let second = spawn_on(&f, "race-1").await;

        let folder = second.worktree().unwrap().path;
        assert!(second.terminal_id().is_some());
        assert!(Path::new(&folder).is_dir());
        for _ in 0..50 {
            tokio::task::yield_now().await;
            assert!(Path::new(&folder).is_dir());
        }
    }
}
