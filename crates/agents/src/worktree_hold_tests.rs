//! CS8908, WF8928d to WF8928h, U2556a, U7371 and NR10 through `agent.worktreeState`: the kept
//! Worktree state, its git fold and its GitHub fold, counted at the spawn helper and the folds' seams.
#![allow(clippy::unwrap_used)]
use super::*;
use crate::github_fold::GithubFold;
use crate::pr_checks::tests::{Gh, HEAD};
use crate::pr_checks::{Answer, Evidence, PrChecks};
use serde_json::{Value, json};
use std::process::Command;
use std::sync::atomic::Ordering::SeqCst;
use std::time::Instant;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn repository() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    std::fs::write(dir.path().join("tracked"), b"original\n").unwrap();
    git(dir.path(), &["add", "tracked"]);
    git(dir.path(), &["commit", "-q", "-m", "fixture"]);
    dir
}

/// Lets background threads finish while the paused clock moves a second per turn.
async fn spin(real: Duration) {
    let end = Instant::now() + real;
    while Instant::now() < end {
        tokio::time::advance(Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
    }
}

fn spawn_calls() -> u64 {
    rpc::busy::snapshot()
        .iter()
        .filter(|row| row.kind == contracts::BusyKind::Spawn)
        .map(|row| row.calls)
        .sum()
}

fn spawn_rows() -> Vec<(String, u64)> {
    rpc::busy::snapshot()
        .into_iter()
        .filter(|row| row.kind == contracts::BusyKind::Spawn)
        .map(|row| (row.name, row.calls))
        .collect()
}

/// Asks counted at the fake `gh`: each ask starts with a read of the branch's pull request.
fn asks(gh: &Gh) -> usize {
    gh.calls()
        .iter()
        .filter(|call| call.contains("/pulls"))
        .count()
}

struct Fixture {
    _dirs: Vec<tempfile::TempDir>,
    repo: PathBuf,
    shared: Arc<Shared>,
    agents: crate::Agents,
    ids: Vec<String>,
}

impl Fixture {
    /// `count` Agents, each on its own Worktree of one repository, read once and settled, asking
    /// GitHub through `github`. `adopted` marks the first as an Adopted Worktree.
    async fn new(count: usize, github: GithubFold, adopted: bool) -> Self {
        let repo = repository();
        git(
            repo.path(),
            &["remote", "add", "origin", "https://github.com/acme/one.git"],
        );
        let (data, _bus, mut shared) =
            crate::store::tests::shared_over_temp_dir(Arc::new(|| 100_000));
        {
            let shared = Arc::get_mut(&mut shared).unwrap();
            shared.project_dir = repo.path().to_owned();
            shared.github = github;
        }
        let mut shared = Arc::try_unwrap(shared).ok().unwrap();
        let shared = Arc::new_cyclic(|me| {
            shared.me = me.clone();
            shared
        });
        let folders = tempfile::tempdir().unwrap();
        let mut ids = Vec::new();
        for index in 0..count {
            let path = folders.path().join(format!("tree-{index}"));
            let branch = format!("branch-{index}");
            git(
                repo.path(),
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    &branch,
                    path.to_str().unwrap(),
                ],
            );
            let node = shared
                .rail()
                .insert(contracts::agent::NodeKind::Agent, "fixture", None, None)
                .unwrap();
            shared
                .rail()
                .set_worktree(
                    crate::rail::agent_id(&node.id).unwrap(),
                    &contracts::agent::Worktree {
                        path: path.to_string_lossy().into_owned(),
                        branch,
                        base: "main".into(),
                        adopted: adopted && index == 0,
                    },
                    None,
                )
                .unwrap();
            ids.push(node.id.clone());
        }
        let agents = crate::store::tests::owner_agents(shared.clone(), data.path());
        for id in &ids {
            agents.worktree_state(id, false).await.unwrap();
        }
        let fixture = Self {
            repo: repo.path().to_owned(),
            _dirs: vec![repo, data, folders],
            shared,
            agents,
            ids,
        };
        fixture.settle().await;
        fixture
    }

    /// Waits until no GitHub ask is queued or running and the worker folded what they marked: idle
    /// for several turns, and none is being folded. Far less than `PENDING`
    /// passes, so a settle never starts a periodic ask of its own.
    async fn settle(&self) {
        let holds = &self.shared.worktree_holds;
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut quiet = 0;
        while quiet < 6 {
            tokio::time::advance(QUIET).await;
            tokio::task::yield_now().await;
            std::thread::park_timeout(Duration::from_millis(10));
            let idle = holds.asks.lock().unwrap().is_empty()
                && holds.asking.lock().unwrap().is_empty()
                && holds.dirty.lock().unwrap().is_empty()
                && holds.folding.lock().unwrap().is_empty();
            quiet = if idle { quiet + 1 } else { 0 };
            assert!(Instant::now() < deadline, "GitHub asks did not finish");
        }
    }

    /// Waits, in real time, for `done`: a change the OS reports to a watcher thread reaches the
    /// hold only when that thread runs, which `settle` cannot see.
    async fn until(&self, what: &str, done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < deadline, "{what} never arrived");
            tokio::time::advance(Duration::from_millis(10)).await;
            tokio::task::yield_now().await;
            std::thread::park_timeout(Duration::from_millis(10));
        }
    }

    fn fold(&self, id: &str) -> Arc<Mutex<Fold>> {
        self.shared.worktree_holds.kept.lock().unwrap()[id]
            .fold
            .clone()
            .unwrap()
    }

    fn reads(&self, id: &str) -> crate::worktree::FoldReads {
        self.fold(id).lock().unwrap().reads()
    }

    async fn wire(&self, id: &str) -> Value {
        serde_json::to_value(self.agents.worktree_state(id, false).await.unwrap()).unwrap()
    }
}

/// An asker with no process: the branch has no pull request.
fn no_pull() -> GithubFold {
    GithubFold::new(Arc::new(|_: &Path, _: &str, _: Option<&str>| {
        Answer::Fresh {
            etag: None,
            body: b"[]".to_vec(),
        }
    }))
}

fn through(gh: &Gh) -> GithubFold {
    GithubFold::with_gh(gh.gh(), Duration::from_secs(5))
}

#[tokio::test(start_paused = true)]
async fn cs8908c_ten_idle_worktrees_start_no_child_in_300_s() {
    let gh = Gh::new("https://github.com/acme/one/pull/23", HEAD, &[], &[]);
    std::fs::remove_file(gh.dir.path().join("pull.json")).unwrap();
    let fixture = Fixture::new(10, through(&gh), false).await;
    let before = spawn_calls();
    for _ in 0..30 {
        tokio::time::advance(Duration::from_secs(10)).await;
        for id in &fixture.ids {
            fixture.agents.worktree_state(id, false).await.unwrap();
        }
    }
    assert_eq!(spawn_calls(), before, "{:?}", spawn_rows());
}

fn status_calls() -> u64 {
    rpc::busy::snapshot()
        .iter()
        .filter(|row| row.kind == contracts::BusyKind::Spawn && row.name == "git status")
        .map(|row| row.calls)
        .sum()
}

#[tokio::test(start_paused = true)]
async fn cs8908e_one_edit_starts_no_git_status_for_any_worktree() {
    let fixture = Fixture::new(10, no_pull(), false).await;
    let before = status_calls();
    let record = fixture
        .shared
        .node(&fixture.ids[0])
        .unwrap()
        .worktree()
        .unwrap();
    std::fs::write(Path::new(&record.path).join("edited"), "x").unwrap();
    spin(Duration::from_millis(1000)).await;
    assert!(
        fixture
            .agents
            .worktree_state(&fixture.ids[0], false)
            .await
            .unwrap()
            .dirty
    );
    // WF8928a: the edit folds in process, so no Worktree starts a `git status`.
    assert_eq!(status_calls() - before, 0);
}

#[tokio::test(start_paused = true)]
async fn wf8928d_reads_start_no_child() {
    let fixture = Fixture::new(10, no_pull(), false).await;
    // A change the worker has not folded yet is still not read by a read.
    let record = fixture
        .shared
        .node(&fixture.ids[0])
        .unwrap()
        .worktree()
        .unwrap();
    let edited = Path::new(&record.path).join("edited");
    std::fs::write(&edited, "x").unwrap();
    fixture
        .shared
        .worktree_holds
        .mark(&fixture.ids[0], |changes| {
            changes.paths.insert(edited);
        });
    let reads: Vec<_> = fixture.ids.iter().map(|id| fixture.reads(id)).collect();
    let spawns = spawn_calls();
    for _ in 0..3 {
        for id in &fixture.ids {
            fixture.agents.worktree_state(id, false).await.unwrap();
        }
        fixture.shared.rail().tree().unwrap();
    }
    assert_eq!(spawn_calls(), spawns, "{:?}", spawn_rows());
    let after: Vec<_> = fixture.ids.iter().map(|id| fixture.reads(id)).collect();
    assert_eq!(after, reads);
}

#[tokio::test(start_paused = true)]
async fn cs8908d_a_head_move_reads_that_worktree_once() {
    let fixture = Fixture::new(10, no_pull(), false).await;
    let reads: Vec<_> = fixture.ids.iter().map(|id| fixture.reads(id)).collect();
    let before = spawn_calls();
    let record = fixture
        .shared
        .node(&fixture.ids[0])
        .unwrap()
        .worktree()
        .unwrap();
    let path = Path::new(&record.path);
    std::fs::write(path.join("work"), "x").unwrap();
    git(path, &["add", "work"]);
    git(path, &["commit", "-q", "-m", "work"]);
    spin(Duration::from_millis(1000)).await;
    assert_eq!(
        fixture
            .agents
            .worktree_state(&fixture.ids[0], false)
            .await
            .unwrap()
            .ahead,
        1
    );
    assert_eq!(fixture.reads(&fixture.ids[0]).counts, reads[0].counts + 1);
    for (id, before) in fixture.ids.iter().zip(&reads).skip(1) {
        assert_eq!(fixture.reads(id), *before);
    }
    assert_eq!(spawn_calls(), before);
}

#[tokio::test(start_paused = true)]
async fn wf8928d_ten_minute_soak_spawns_nothing() {
    // Each branch has a PR whose checks ended and whose auto-merge is off: nothing can change it.
    let gh = Gh::new(
        "https://github.com/acme/one/pull/23",
        HEAD,
        &[("check", "success")],
        &["check"],
    );
    let fixture = Fixture::new(10, through(&gh), false).await;
    assert_eq!(fixture.wire(&fixture.ids[0]).await["pr"]["number"], 23);
    let before = spawn_calls();
    for _ in 0..60 {
        tokio::time::advance(Duration::from_secs(10)).await;
        tokio::task::yield_now().await;
        for id in &fixture.ids {
            fixture.agents.worktree_state(id, false).await.unwrap();
        }
    }
    assert_eq!(spawn_calls(), before, "{:?}", spawn_rows());
}

/// One `agent.worktreeState` read's fold reads, spawns, bytes allocated and reply size.
async fn one_read(fixture: &Fixture) -> (crate::worktree::FoldReads, u64, usize, usize) {
    let id = &fixture.ids[0];
    let (reads, spawns) = (fixture.reads(id), spawn_calls());
    let region = stats_alloc::Region::new(crate::ALLOCATOR);
    let state = fixture.agents.worktree_state(id, false).await.unwrap();
    let bytes = region.change().bytes_allocated;
    let reply = serde_json::to_vec(&state).unwrap().len();
    assert_eq!(fixture.reads(id), reads);
    (reads, spawn_calls() - spawns, bytes, reply)
}

#[tokio::test(start_paused = true)]
async fn wf8928e_worktree_state_cost_is_flat_in_worktree_count() {
    let one = Fixture::new(1, no_pull(), false).await;
    let many = Fixture::new(49, no_pull(), false).await;
    let (_, one_spawns, one_bytes, one_reply) = one_read(&one).await;
    let (_, many_spawns, many_bytes, many_reply) = one_read(&many).await;
    assert_eq!((one_spawns, many_spawns), (0, 0));
    assert_eq!(one_reply, many_reply);
    assert_eq!(one_bytes, many_bytes);
}

#[tokio::test(start_paused = true)]
async fn wf8928f_other_tool_worktrees_are_never_read() {
    let fixture = Fixture::new(2, no_pull(), true).await;
    let other = fixture._dirs[2].path().join("other");
    git(
        &fixture.repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "other",
            other.to_str().unwrap(),
        ],
    );
    spin(Duration::from_millis(1000)).await;
    let reads: Vec<_> = fixture.ids.iter().map(|id| fixture.reads(id)).collect();
    std::fs::write(other.join("edited"), "x").unwrap();
    std::fs::write(other.join("tracked"), "changed").unwrap();
    spin(Duration::from_millis(1000)).await;
    let kept: Vec<String> = {
        let kept = fixture.shared.worktree_holds.kept.lock().unwrap();
        let mut paths: Vec<String> = kept.values().map(|k| k.record.path.clone()).collect();
        paths.sort();
        paths
    };
    assert!(kept.iter().all(|path| !path.ends_with("other")), "{kept:?}");
    assert_eq!(kept.len(), 2);
    let after: Vec<_> = fixture.ids.iter().map(|id| fixture.reads(id)).collect();
    assert_eq!(after, reads, "an other-tool Worktree's change was folded");
    // The Adopted Worktree is read as a roundup one: an edit in it folds.
    let adopted = fixture
        .shared
        .node(&fixture.ids[0])
        .unwrap()
        .worktree()
        .unwrap();
    assert!(adopted.adopted);
    std::fs::write(Path::new(&adopted.path).join("edited"), "x").unwrap();
    spin(Duration::from_millis(1000)).await;
    assert!(
        fixture
            .agents
            .worktree_state(&fixture.ids[0], false)
            .await
            .unwrap()
            .dirty
    );
}

#[tokio::test(start_paused = true)]
async fn wf8928h_user_actions_run_git_without_waiting_for_the_fold() {
    let fixture = Fixture::new(1, no_pull(), false).await;
    fixture
        .shared
        .rail()
        .set_worktrees(&contracts::project::Worktrees {
            on: true,
            check: Some("true".into()),
        })
        .unwrap();
    let id = &fixture.ids[0];
    let record = fixture.shared.node(id).unwrap().worktree().unwrap();
    let path = Path::new(&record.path);
    std::fs::write(path.join("work"), "x").unwrap();
    git(path, &["add", "work"]);
    git(path, &["commit", "-q", "-m", "work"]);
    let fold = fixture.fold(id);
    let before = spawn_calls();
    // Another thread keeps the fold busy for both actions: neither waits for it.
    let (parked, release) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
    let busy = std::thread::spawn(move || {
        let _busy = fold.lock().unwrap();
        parked.0.send(()).unwrap();
        release.1.recv().unwrap();
    });
    parked.1.recv().unwrap();
    let changed = fixture
        .agents
        .changed_files(id, contracts::agent::CompareTarget::Tree)
        .await;
    assert!(changed.is_ok(), "{changed:?}");
    fixture.agents.land(id).await.unwrap();
    release.0.send(()).unwrap();
    busy.join().unwrap();
    assert!(
        spawn_calls() > before,
        "the actions ran no git of their own"
    );
    spin(Duration::from_millis(1000)).await;
    let kept = fixture.agents.worktree_state(id, false).await.unwrap();
    assert_eq!(kept, fixture.agents.worktree_state(id, true).await.unwrap());
    assert_eq!(
        git(&fixture.repo, &["rev-parse", "main"]),
        git(path, &["rev-parse", "HEAD"])
    );
}

#[tokio::test(start_paused = true)]
async fn wf8928g_asks_only_while_a_check_runs_or_auto_merge_is_armed() {
    let url = "https://github.com/acme/one/pull/23";
    let gh = Gh::new(url, HEAD, &[("check", "pending")], &["check"]);
    let fixture = Fixture::new(1, through(&gh), false).await;
    let id = &fixture.ids[0];
    assert_eq!(fixture.wire(id).await["ci"]["state"], "running");
    let first = asks(&gh);
    assert_eq!(first, 1);
    // A running check: asked again each `PENDING`.
    tokio::time::advance(PENDING).await;
    fixture.settle().await;
    assert_eq!(asks(&gh), first + 1);
    // The check ends and auto-merge is armed: still asked.
    gh.runs(&[("check", "success")]);
    gh.pull(url, HEAD, true);
    tokio::time::advance(PENDING).await;
    fixture.settle().await;
    assert_eq!(
        fixture.wire(id).await["ci"]["state"],
        "passed",
        "{:?}",
        gh.calls()
    );
    tokio::time::advance(PENDING).await;
    fixture.settle().await;
    let armed = asks(&gh);
    assert_eq!(armed, first + 3);
    // Disarmed with checks ended: never asked again.
    gh.pull(url, HEAD, false);
    tokio::time::advance(PENDING).await;
    fixture.settle().await;
    let settled = asks(&gh);
    assert_eq!(settled, armed + 1);
    for _ in 0..10 {
        tokio::time::advance(PENDING).await;
        fixture.settle().await;
    }
    assert_eq!(asks(&gh), settled);
}

#[tokio::test(start_paused = true)]
async fn wf8928g_push_and_agent_gh_command_trigger_one_ask() {
    let gh = Gh::new(
        "https://github.com/acme/one/pull/23",
        HEAD,
        &[("check", "success")],
        &["check"],
    );
    let fixture = Fixture::new(1, through(&gh), false).await;
    let id = fixture.ids[0].clone();
    let record = fixture.shared.node(&id).unwrap().worktree().unwrap();
    assert_eq!(asks(&gh), 1);
    // A push of the branch writes its remote ref in the Project's refs.
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare"]);
    git(
        &fixture.repo,
        &["remote", "add", "mirror", remote.path().to_str().unwrap()],
    );
    git(
        Path::new(&record.path),
        &["push", "-q", "mirror", &record.branch],
    );
    fixture.until("the push's ask", || asks(&gh) >= 2).await;
    fixture.settle().await;
    assert_eq!(asks(&gh), 2);
    // An Agent's finished `gh` command asks once; another command asks nothing.
    fixture.shared.runs().put(
        &id,
        crate::Slot::Running(crate::Run::fixture(Arc::new(|| 0), true)),
    );
    for (call, command) in [("a", "ls -la"), ("b", "cd x && gh pr merge 23 --auto")] {
        for payload in [
            json!({"hook_event_name":"PreToolUse","tool_use_id":call,"tool_name":"Bash","tool_input":{"command":command}}),
            json!({"hook_event_name":"PostToolUse","tool_use_id":call,"tool_response":"ok"}),
        ] {
            fixture
                .shared
                .observe(
                    contracts::Actor::daemon(),
                    &id,
                    "1",
                    crate::Observation::Signal(payload),
                )
                .unwrap();
        }
        fixture.settle().await;
    }
    assert_eq!(asks(&gh), 3);
}

#[tokio::test(start_paused = true)]
async fn wf8928g_a_push_reported_only_by_its_new_remote_folder_asks_once() {
    let gh = Gh::new(
        "https://github.com/acme/one/pull/23",
        HEAD,
        &[("check", "success")],
        &["check"],
    );
    let fixture = Fixture::new(1, through(&gh), false).await;
    let branch = fixture
        .shared
        .node(&fixture.ids[0])
        .unwrap()
        .worktree()
        .unwrap()
        .branch;
    assert_eq!(asks(&gh), 1);
    // Linux arms a new folder's watch after the push wrote the ref into it: only the folder is told.
    let elsewhere = tempfile::tempdir().unwrap();
    let remotes = elsewhere.path().join("refs/remotes");
    std::fs::create_dir_all(remotes.join("mirror")).unwrap();
    std::fs::write(remotes.join("mirror").join(&branch), HEAD).unwrap();
    fixture.shared.worktree_holds.mark_ref(&remotes, false);
    fixture.settle().await;
    assert_eq!(asks(&gh), 2);
}

#[test]
fn wf8928g_not_modified_keeps_state_and_age_moves() {
    let gh = Gh::new(
        "https://github.com/acme/one/pull/23",
        HEAD,
        &[("check", "success")],
        &["check"],
    );
    let github = through(&gh);
    // The first ask finds the pull request by branch; the next reads it by number.
    github.ask("agent", gh.dir.path(), "work", 50);
    let first = github.ask("agent", gh.dir.path(), "work", 100);
    assert_eq!(first.read_at, Some(100));
    let calls = gh.calls().len();
    let again = github.ask("agent", gh.dir.path(), "work", 400);
    let asked: Vec<String> = gh.calls().split_off(calls);
    assert!(
        !asked.is_empty() && asked.iter().all(|call| call.ends_with(" etag")),
        "{asked:?}"
    );
    let undated = |evidence: Option<Evidence>| match evidence {
        Some(Evidence::Complete(read)) => Some(PrChecks { read_at: 0, ..read }),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        (again.pull, again.ci, undated(again.evidence)),
        (first.pull, first.ci, undated(first.evidence))
    );
    assert_eq!((again.read_at, again.behind), (Some(400), false));
}

#[test]
fn wf8928g_folded_state_shows_its_age() {
    let gh = Gh::new(
        "https://github.com/acme/one/pull/23",
        HEAD,
        &[("check", "success")],
        &["check"],
    );
    let github = through(&gh);
    github.ask("agent", gh.dir.path(), "work", 100);
    let wire = |head: &str| {
        let mut state = WorktreeState {
            ahead: 0,
            behind: 0,
            dirty: false,
            landed: Vec::new(),
            ci: None,
            pr: None,
            integrated: None,
            evidence: None,
        };
        with_github(&mut state, &github.folded("agent").unwrap(), Some(head));
        serde_json::to_value(state).unwrap()
    };
    let fresh = wire(HEAD);
    assert_eq!(
        fresh["pr"],
        json!({"number":23,"stale":false,"draft":false,"read_at":100,"url":"https://github.com/acme/one/pull/23"})
    );
    assert_eq!(
        fresh["ci"],
        json!({"state":"passed","stale":false,"read_at":100})
    );
    assert_eq!(fresh["evidence"]["stale"], false);
    // The next ask gets no answer: every mark keeps its state and shows the older read.
    gh.put("fail", "1");
    github.ask("agent", gh.dir.path(), "work", 700);
    let behind = wire(HEAD);
    assert_eq!(
        behind["pr"],
        json!({"number":23,"stale":true,"draft":false,"read_at":100,"url":"https://github.com/acme/one/pull/23"})
    );
    assert_eq!(
        behind["ci"],
        json!({"state":"passed","stale":true,"read_at":100})
    );
    assert_eq!(behind["evidence"]["stale"], true);
    assert_eq!(behind["evidence"]["read_at"], 100);
}

#[test]
fn u7371d_the_pr_fact_carries_the_pulls_html_url() {
    let gh = Gh::new("https://github.com/acme/one/pull/23", HEAD, &[], &[]);
    let github = through(&gh);
    github.ask("agent", gh.dir.path(), "work", 100);
    let mut state = WorktreeState {
        ahead: 0,
        behind: 0,
        dirty: false,
        landed: Vec::new(),
        ci: None,
        pr: None,
        integrated: None,
        evidence: None,
    };
    with_github(&mut state, &github.folded("agent").unwrap(), Some(HEAD));
    assert_eq!(
        state.pr.and_then(|pr| pr.url).as_deref(),
        Some("https://github.com/acme/one/pull/23")
    );
}

/// U2556a: git is the authority for ahead, behind and dirty; GitHub's facts join it and go stale or
/// away with GitHub's own answer.
#[tokio::test(start_paused = true)]
async fn u2556a_base_state_is_authoritative_with_optional_wire_facts() {
    let gh = Gh::new(
        "https://github.com/acme/one/pull/23",
        HEAD,
        &[("check", "success")],
        &["check"],
    );
    let fixture = Fixture::new(1, through(&gh), false).await;
    let id = &fixture.ids[0];
    let record = fixture.shared.node(id).unwrap().worktree().unwrap();
    let path = Path::new(&record.path);
    std::fs::write(path.join("committed"), "ahead").unwrap();
    git(path, &["add", "committed"]);
    git(path, &["commit", "-q", "-m", "ahead"]);
    std::fs::write(fixture.repo.join("base-file"), "behind").unwrap();
    git(&fixture.repo, &["add", "base-file"]);
    git(&fixture.repo, &["commit", "-q", "-m", "behind"]);
    let wire = async |fresh| {
        let mut wire =
            serde_json::to_value(fixture.agents.worktree_state(id, fresh).await.unwrap()).unwrap();
        for fact in ["ci", "pr"] {
            if let Some(fact) = wire.get_mut(fact).and_then(Value::as_object_mut) {
                fact.remove("read_at");
                fact.remove("url");
            }
        }
        wire.as_object_mut().unwrap().remove("evidence");
        wire
    };
    assert_eq!(
        wire(true).await,
        json!({"ahead":1,"behind":1,"dirty":false,"ci":{"state":"passed","stale":false},"pr":{"number":23,"stale":false,"draft":false}})
    );
    std::fs::create_dir(path.join(".roundup")).unwrap();
    std::fs::write(path.join(".roundup/only"), "internal").unwrap();
    assert_eq!(wire(true).await["dirty"], false);
    for (name, staged) in [
        ("tracked", false),
        ("committed", true),
        ("untracked", false),
    ] {
        std::fs::write(path.join(name), "changed").unwrap();
        if staged {
            git(path, &["add", name]);
        }
        assert_eq!(wire(true).await["dirty"], true);
        if name == "untracked" {
            std::fs::remove_file(path.join(name)).unwrap();
        } else {
            git(path, &["restore", "--staged", "--worktree", name]);
        }
    }
    gh.put("fail", "1");
    fixture.shared.worktree_holds.ask(id);
    fixture.settle().await;
    assert_eq!(
        wire(false).await,
        json!({"ahead":1,"behind":1,"dirty":false,"ci":{"state":"passed","stale":true},"pr":{"number":23,"stale":true,"draft":false}})
    );
    std::fs::remove_file(gh.dir.path().join("fail")).unwrap();
    std::fs::remove_file(gh.dir.path().join("pull.json")).unwrap();
    fixture.shared.worktree_holds.ask(id);
    fixture.settle().await;
    assert_eq!(
        wire(false).await,
        json!({"ahead":1,"behind":1,"dirty":false})
    );
}

#[tokio::test(start_paused = true)]
async fn u7371a_gh_is_draft_reaches_the_contract() {
    for (draft, want) in [("true", Some(true)), ("false", Some(false)), ("null", None)] {
        let gh = Gh::new("https://github.com/acme/one/pull/23", HEAD, &[], &[]);
        let pull = std::fs::read_to_string(gh.dir.path().join("pull.json")).unwrap();
        gh.put(
            "pull.json",
            &pull.replace(r#""draft":false"#, &format!(r#""draft":{draft}"#)),
        );
        let fixture = Fixture::new(1, through(&gh), false).await;
        let pr = fixture.wire(&fixture.ids[0]).await["pr"].clone();
        assert_eq!(pr["number"], 23);
        assert_eq!(pr["draft"].as_bool(), want, "{draft}");
    }
}

/// U7371b: the branch is integrated when it has commits its Base lacks and their change is in the
/// Base already, picked or squashed; a branch at its Base or ahead of it is not.
#[tokio::test(start_paused = true)]
async fn u7371b_integrated_state_reaches_the_contract() {
    for (case, want) in [
        ("picked", Some(true)),
        ("squashed", Some(true)),
        ("empty", None),
        ("ahead", None),
    ] {
        let fixture = Fixture::new(1, no_pull(), false).await;
        let id = &fixture.ids[0];
        let record = fixture.shared.node(id).unwrap().worktree().unwrap();
        let path = Path::new(&record.path);
        if case != "empty" {
            for name in ["one", "two"] {
                std::fs::write(path.join(name), name).unwrap();
                git(path, &["add", name]);
                git(path, &["commit", "-q", "-m", name]);
            }
        }
        if case == "picked" || case == "squashed" {
            // The Base moves on first, so a pick is a new commit, never the branch's own.
            std::fs::write(fixture.repo.join("base"), "base").unwrap();
            git(&fixture.repo, &["add", "base"]);
            git(&fixture.repo, &["commit", "-q", "-m", "base"]);
        }
        match case {
            "picked" => {
                git(
                    &fixture.repo,
                    &["cherry-pick", &format!("main..{}", record.branch)],
                );
            }
            "squashed" => {
                git(&fixture.repo, &["merge", "-q", "--squash", &record.branch]);
                git(&fixture.repo, &["commit", "-q", "-m", "squash"]);
            }
            _ => {}
        }
        let wire =
            serde_json::to_value(fixture.agents.worktree_state(id, true).await.unwrap()).unwrap();
        assert_eq!(wire["integrated"].as_bool(), want, "{case}");
    }
}

/// NR10: the public `agent.worktreeState` carries the repository, PR head and complete
/// required-check set, and every gap stays distinct from a complete pass.
#[tokio::test(start_paused = true)]
async fn nr10_public_worktree_evidence_preserves_head_and_completeness() {
    let gh = Gh::new("https://github.com/acme/one/pull/23", HEAD, &[], &["check"]);
    let fixture = Fixture::new(1, through(&gh), false).await;
    let id = fixture.ids[0].clone();
    let record = fixture.shared.node(&id).unwrap().worktree().unwrap();
    let path = Path::new(&record.path);
    let head = git(path, &["rev-parse", "HEAD"]);
    let ask = async |url: &str, runs: &[(&str, &str)]| {
        gh.pull(url, &head, false);
        gh.runs(runs);
        fixture.shared.worktree_holds.ask(&id);
        fixture.settle().await;
        fixture.wire(&id).await["evidence"].clone()
    };
    let one = ask(
        "https://github.com/acme/one/pull/23",
        &[("check", "success")],
    )
    .await;
    assert_eq!(one["state"], "complete");
    assert_eq!(one["repository"], "github.com/acme/one");
    assert_eq!(one["head"], head.as_str());
    assert_eq!(
        one["checks"],
        json!([{"name":"check","conclusion":"passed"}])
    );
    assert_eq!(one["stale"], false);

    let two = ask(
        "https://github.com/acme/two/pull/23",
        &[("check", "success")],
    )
    .await;
    assert_eq!(two["repository"], "github.com/acme/two");
    assert_ne!(one["revision"], two["revision"]);

    let waiting = ask(
        "https://github.com/acme/two/pull/23",
        &[("check", "pending")],
    )
    .await;
    assert_eq!(waiting["state"], "incomplete");
    assert_eq!(waiting["stale"], false);
    assert_eq!(waiting["checks"], json!([]));
    assert_eq!(waiting["head"], head.as_str());
    assert!(waiting["read_at"].as_u64().unwrap() > 0);
    assert!(waiting["revision"].is_null());

    // A fix is committed: the evidence names a head the branch has left, so it cannot authorize.
    let complete = ask(
        "https://github.com/acme/two/pull/23",
        &[("check", "success")],
    )
    .await;
    assert_eq!(complete["state"], "complete");
    git(path, &["commit", "-q", "--allow-empty", "-m", "fix"]);
    spin(Duration::from_millis(1000)).await;
    let moved = fixture.wire(&id).await["evidence"].clone();
    assert_eq!(moved["stale"], true, "{moved}");
    // GitHub reads the pushed head: the evidence is current again.
    let pushed = git(path, &["rev-parse", "HEAD"]);
    gh.pull("https://github.com/acme/two/pull/23", &pushed, false);
    fixture.shared.worktree_holds.ask(&id);
    fixture.settle().await;
    let current = fixture.wire(&id).await["evidence"].clone();
    assert_eq!(
        (&current["head"], &current["stale"]),
        (&json!(pushed), &json!(false))
    );
    // An ask that gets no answer keeps the evidence and marks it stale.
    gh.put("fail", "4");
    fixture.shared.worktree_holds.ask(&id);
    fixture.settle().await;
    let stale = fixture.wire(&id).await["evidence"].clone();
    assert_eq!(
        (&stale["state"], &stale["stale"]),
        (&json!("complete"), &json!(true))
    );
}

/// NR10: with no pull request ever read, an unusable `gh` is evidence that says why, never a pass.
#[tokio::test(start_paused = true)]
async fn nr10_public_evidence_names_an_unusable_gh() {
    let missing = GithubFold::with_gh(PathBuf::from("/nonexistent/gh"), Duration::from_secs(1));
    let fixture = Fixture::new(1, missing, false).await;
    assert_eq!(
        fixture.wire(&fixture.ids[0]).await["evidence"],
        json!({"state":"unavailable","stale":false,"checks":[]})
    );
}

struct Arming {
    write: Mutex<Option<PathBuf>>,
}

impl crate::file_stream::Backend for Arming {
    fn start(&self, _since: Option<u64>, _sink: crate::file_stream::Sink) -> bool {
        false
    }
    fn watch(&self, _path: &Path, _recursive: bool) -> std::io::Result<()> {
        if let Some(file) = self.write.lock().unwrap().take() {
            std::fs::write(file, "x")?;
        }
        Ok(())
    }
    fn unwatch(&self, _path: &Path) {}
}

#[tokio::test(start_paused = true)]
async fn wa10647a_change_before_the_root_watch_arms_is_marked() {
    let fixture = Fixture::new(2, no_pull(), false).await;
    let holds = &fixture.shared.worktree_holds;
    let rehold = |index: usize, write: Option<&str>| {
        let id = &fixture.ids[index];
        let kept = holds.kept.lock().unwrap().remove(id).unwrap();
        let root = PathBuf::from(&kept.record.path);
        let stream = crate::file_stream::Stream::new(
            Box::new(Arming {
                write: Mutex::new(write.map(|name| root.join(name))),
            }),
            None,
        );
        fixture
            .shared
            .hold_worktree_on(Some(&stream), id, kept.record, kept.state, kept.fold);
        stream
    };
    let _changed = rehold(0, Some("armed-late"));
    let _quiet = rehold(1, None);
    let before = status_calls();
    spin(Duration::from_millis(1000)).await;
    assert!(
        fixture
            .agents
            .worktree_state(&fixture.ids[0], false)
            .await
            .unwrap()
            .dirty
    );
    assert!(
        !fixture
            .agents
            .worktree_state(&fixture.ids[1], false)
            .await
            .unwrap()
            .dirty
    );
    assert_eq!(status_calls() - before, 0);
}

#[tokio::test(start_paused = true)]
async fn wf8928i_reads_during_a_first_read_open_no_second_fold() {
    let fixture = Fixture::new(1, no_pull(), false).await;
    let (holds, id) = (&fixture.shared.worktree_holds, &fixture.ids[0]);
    holds.kept.lock().unwrap().remove(id);
    let before = holds.opens.load(SeqCst);
    let read = || fixture.agents.worktree_state(id, false);
    let states = <[_; 4]>::from(tokio::join!(read(), read(), read(), read())).map(Result::ok);
    assert!(states.iter().all(|s| s.is_some() && *s == states[0]));
    assert_eq!(holds.opens.load(SeqCst) - before, 1, "one fold");
}

#[tokio::test(start_paused = true)]
async fn wf8928j_a_fourth_fold_waits_while_three_run() {
    let fixture = Fixture::new(1, no_pull(), false).await;
    let holds = &fixture.shared.worktree_holds;
    let three = u32::try_from(FOLDS).unwrap();
    let running = holds.folds.0.clone().acquire_many_owned(three).await;
    let before = holds.opens.load(SeqCst);
    let opened = || holds.opens.load(SeqCst) - before;
    let (shared, id) = (fixture.shared.clone(), fixture.ids[0].clone());
    let read = tokio::spawn(async move { shared.first_worktree_state(&id, false).await.is_ok() });
    spin(Duration::from_millis(300)).await;
    assert_eq!(opened(), 0, "a fold opened while {FOLDS} ran");
    drop(running);
    assert!(read.await.unwrap());
    assert_eq!(opened(), 1);
}
