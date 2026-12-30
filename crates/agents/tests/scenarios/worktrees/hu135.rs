use super::*;
use contracts::Actor;
use rpc::{Module, RpcError};

use super::provisioning::spawn_on;

fn assert_reused(again: &RailNode, earlier: &RailNode) {
    let (again, earlier) = (again.worktree().unwrap(), earlier.worktree().unwrap());
    assert_eq!(
        (&again.path, &again.branch, &again.base),
        (&earlier.path, &earlier.branch, &earlier.base)
    );
    assert!(again.adopted);
}

fn holding_git(dir: &Path) -> (Git, PathBuf) {
    let broken = dir.join("broken");
    std::fs::write(&broken, "").unwrap();
    let git = wrapped_git(
        dir,
        &format!(
            "if [ -e '{}' ]; then case \"$1 $2\" in \"update-ref -d\"|\"worktree remove\"|\"branch -D\"|\"branch -d\") echo fake failure >&2; exit 1;; esac; fi\nexec \"$REAL\" \"$@\"",
            broken.display()
        ),
    );
    (git, broken)
}

async fn spawn_named(f: &Fixture, caller: &str, branch: &str) -> Result<RailNode, RpcError> {
    spawn_with(f, caller, json!({"worktree": {"branch": branch}})).await
}

async fn spawn_with(f: &Fixture, caller: &str, extra: Value) -> Result<RailNode, RpcError> {
    let mut ctx = f.ctx();
    ctx.actor = Actor {
        kind: contracts::ActorKind::Agent,
        id: caller.to_owned(),
        parent: None,
    };
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let mut params = json!({"name": "audit", "cwd": cwd, "role": "job"});
    params
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    let node = f.agents.call(&ctx, "agent.spawn", params).await?;
    Ok(serde_json::from_value(node).unwrap())
}

#[tokio::test]
async fn hu135_a_spawn_after_a_terminal_that_never_started_starts_a_new_terminal_in_the_worktree() {
    let wrapper = tempfile::tempdir().unwrap();
    let (git, broken) = holding_git(wrapper.path());
    let f = Fixture::in_git_project("sleep 30", git);
    let caller = f.spawn(None, None).await.unwrap().base.id;

    spawn_named(&f, &caller, "audit-1").await.unwrap_err();
    let dead: Vec<RailNode> = f
        .tree()
        .await
        .into_iter()
        .filter(|node| node.worktree().is_some())
        .collect();
    assert_eq!(dead.len(), 1);
    assert!(dead[0].terminal_id().is_none());

    std::fs::remove_file(broken).unwrap();
    let again = spawn_named(&f, &caller, "audit-1").await.unwrap();

    assert_ne!(again.id, dead[0].id);
    assert!(again.terminal_id().is_some());
    assert_reused(&again, &dead[0]);
}

#[tokio::test]
async fn hu135_a_spawn_cut_off_after_its_worktree_still_starts_its_terminal() {
    let wrapper = tempfile::tempdir().unwrap();
    let (git, broken) = holding_git(wrapper.path());
    let f = Fixture::in_git_project("sleep 30", git);
    let caller = f.spawn(None, None).await.unwrap().base.id;

    let freed = async {
        loop {
            let held = f.tree().await.iter().any(|node| node.worktree().is_some());
            if held {
                std::fs::remove_file(&broken).unwrap();
                return;
            }
            tokio::task::yield_now().await;
        }
    };
    let (node, ()) = tokio::join!(spawn_named(&f, &caller, "audit-2"), freed);

    let node = node.unwrap();
    assert!(node.terminal_id().is_some());
    assert_eq!(
        f.tree()
            .await
            .iter()
            .filter(|row| row.worktree().is_some())
            .count(),
        1
    );
}

#[tokio::test]
async fn hu135_an_ended_agent_on_the_branch_does_not_block_a_new_spawn() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let first = spawn_on(&f, "audit-3").await;
    let terminal = first.terminal_id().expect("a started Terminal");
    f.terminals.kill(&terminal).await.unwrap();

    let second = spawn_on(&f, "audit-3").await;

    assert_ne!(second.id, first.id);
    let (second, first) = (second.worktree().unwrap(), first.worktree().unwrap());
    assert_eq!((&second.branch, &second.base), (&first.branch, &first.base));
    assert!(Path::new(&second.path).is_dir());
}

fn ordered(branch: &str) -> Value {
    json!({"worktree": {"branch": branch}, "order": {"kind": "work", "ask": "write the hours", "limits": []}})
}

fn without_claude(f: &Fixture) -> (PathBuf, Vec<u8>) {
    let bin = f.dir.path().join("fake-claude");
    let saved = std::fs::read(&bin).unwrap();
    std::fs::remove_file(&bin).unwrap();
    (bin, saved)
}

#[tokio::test]
async fn hu135_a_spawn_with_an_order_whose_start_fails_once_starts_on_the_second_try() {
    let wrapper = tempfile::tempdir().unwrap();
    let (git, broken) = holding_git(wrapper.path());
    let f = Fixture::in_git_project("sleep 30", git);
    let caller = f.spawn(None, None).await.unwrap().base.id;
    let (bin, saved) = without_claude(&f);

    spawn_with(&f, &caller, ordered("audit-4"))
        .await
        .unwrap_err();
    std::fs::write(&bin, saved).unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::remove_file(broken).unwrap();
    let node = spawn_with(&f, &caller, ordered("audit-4")).await.unwrap();

    assert!(node.terminal_id().is_some());
}

#[tokio::test]
async fn hu135_a_spawn_with_an_order_whose_start_fails_twice_names_the_start_failure() {
    let wrapper = tempfile::tempdir().unwrap();
    let (git, _broken) = holding_git(wrapper.path());
    let f = Fixture::in_git_project("sleep 30", git);
    let caller = f.spawn(None, None).await.unwrap().base.id;
    without_claude(&f);

    spawn_with(&f, &caller, ordered("audit-5"))
        .await
        .unwrap_err();
    let second = spawn_with(&f, &caller, ordered("audit-5"))
        .await
        .unwrap_err();

    assert!(
        !second.to_string().contains("UNIQUE constraint"),
        "{second}"
    );
    assert!(second.to_string().contains("cannot start"), "{second}");
}
