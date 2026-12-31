use std::time::{Duration, Instant};

use super::g2c::Remote;
use super::spare::{kept, ready};
use crate::common::{log_to_stderr, logged, until_holds};

use super::*;

fn lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn with_origin(f: &Fixture) -> tempfile::TempDir {
    let origin = tempfile::tempdir().unwrap();
    git_output(origin.path(), &["init", "-q", "--bare"]);
    let project = f.dir.path();
    let url = origin.path().to_string_lossy().into_owned();
    git_output(project, &["remote", "add", "origin", &url]);
    git_output(project, &["push", "-q", "-u", "origin", "HEAD"]);
    origin
}

fn refs(project: &Path) -> String {
    git_output(project, &["for-each-ref", "refs/remotes"])
}

fn counting_fixture() -> (Fixture, PathBuf, tempfile::TempDir, tempfile::TempDir) {
    let tools = tempfile::tempdir().unwrap();
    let fetches = tools.path().join("fetches");
    let git = wrapped_git(
        tools.path(),
        &format!(
            "for a in \"$@\"; do [ \"$a\" = fetch ] && echo fetch >> '{}' && break; done\nexec \"$REAL\" \"$@\"",
            fetches.display()
        ),
    );
    let f = Fixture::in_git_project("sleep 30", git);
    std::fs::remove_file(f.dir.path().join(".roundup/spare.json")).unwrap();
    let origin = with_origin(&f);
    (f, fetches, tools, origin)
}

#[tokio::test]
async fn g2d_the_refresh_runs_on_open_on_turn_on_after_a_push_and_after_a_spawn() {
    let (f, fetches, _tools, _origin) = counting_fixture();

    f.agents.refresh_on_open();
    until_holds("the refresh on open", || lines(&fetches).len() == 1).await;

    set_worktrees(&f, true, None).await;
    until_holds("the refresh on turn on", || lines(&fetches).len() == 2).await;

    f.agents.pushed();
    until_holds("the refresh after a push", || lines(&fetches).len() == 3).await;

    f.spawn(None, None).await.unwrap();
    until_holds("the refresh after a spawn", || lines(&fetches).len() == 4).await;
}

#[tokio::test(start_paused = true)]
async fn g2d_thirty_idle_minutes_run_no_fetch() {
    let (f, fetches, _tools, _origin) = counting_fixture();
    set_worktrees(&f, true, None).await;
    tokio::task::yield_now().await;
    let before = lines(&fetches).len();

    tokio::time::advance(Duration::from_secs(30 * 60)).await;
    tokio::task::yield_now().await;

    assert_eq!(lines(&fetches).len(), before);
}

#[tokio::test]
async fn g2d_one_spawn_runs_one_fetch_after_its_exec() {
    let (f, fetches, _tools, _origin) = counting_fixture();
    set_worktrees(&f, true, None).await;
    until_holds("the turn-on refresh", || lines(&fetches).len() == 1).await;

    f.spawn(None, None).await.unwrap();

    until_holds("one fetch after the exec", || lines(&fetches).len() == 2).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(lines(&fetches).len(), 2);
}

#[tokio::test]
async fn g2d_one_push_runs_one_fetch() {
    let (f, fetches, _tools, _origin) = counting_fixture();

    f.agents.pushed();

    until_holds("the fetch after a push", || lines(&fetches).len() == 1).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(lines(&fetches).len(), 1);
}

#[tokio::test]
async fn g2d_a_ref_write_starts_no_fetch() {
    let (f, fetches, _tools, _origin) = counting_fixture();
    set_worktrees(&f, true, None).await;
    until_holds("the turn-on refresh", || lines(&fetches).len() == 1).await;

    git_output(
        f.dir.path(),
        &["update-ref", "refs/remotes/origin/other", "HEAD"],
    );
    tokio::time::sleep(Duration::from_millis(300)).await;

    assert_eq!(lines(&fetches).len(), 1);
}

#[test]
fn g2d_an_unreachable_remote_leaves_the_refs_and_logs_one_line() {
    let r = Remote::new();
    r.push_commit("main");
    let before = refs(&r.project);
    let tools = tempfile::tempdir().unwrap();
    let git = wrapped_git(
        tools.path(),
        "for a in \"$@\"; do [ \"$a\" = fetch ] && sleep 30 && break; done\nexec \"$REAL\" \"$@\"",
    )
    .with_network_limit(Duration::from_millis(300));

    let started = Instant::now();
    let line = git.refresh(&r.project).unwrap_err();

    assert!(started.elapsed() < Duration::from_secs(5));
    assert!(line.contains("did not answer"), "{line}");
    assert_eq!(refs(&r.project), before);
}

#[test]
fn g2d_planning_runs_no_fetch() {
    let r = Remote::new();
    r.push_commit("main");
    let tools = tempfile::tempdir().unwrap();
    let ran = tools.path().join("ran");
    let git = wrapped_git(
        tools.path(),
        &format!(
            "case \"$1\" in fetch|ls-remote) touch '{}';; esac\nexec \"$REAL\" \"$@\"",
            ran.display()
        ),
    );

    let plan = git.plan_on(&r.project, "1", Some("other")).unwrap();

    assert!(!ran.exists());
    assert_eq!(plan.commit, r.head());
}

#[test]
fn g2d_a_spawn_starts_at_the_last_fetched_tip() {
    let r = Remote::new();
    let fetched = r.push_commit("main");
    let git = Git::from_env();
    git.refresh(&r.project).unwrap();
    r.push_commit("main");

    assert_eq!(git.plan_on(&r.project, "1", None).unwrap().commit, fetched);
}

#[tokio::test]
async fn g2d_no_setting_keeps_one_bare_spare() {
    let (f, log) = kept(None, None);
    set_worktrees(&f, true, None).await;

    f.agents.keep_spares().await;

    assert_eq!(ready(&f).len(), 1);
    assert!(log.lock().unwrap().is_empty(), "no prepare, no refresh");
}

#[tokio::test]
async fn g2d_a_count_of_zero_keeps_none() {
    let (f, _) = kept(Some(r#"{"count": 0}"#), None);

    f.agents.keep_spares().await;

    assert!(!f.dir.path().join(".roundup/spares").exists());
}

fn big_project(script: &str, git: Git) -> Fixture {
    let f = Fixture::in_git_project(script, git);
    std::fs::remove_file(f.dir.path().join(".roundup/spare.json")).unwrap();
    let files = f.dir.path().join("files");
    std::fs::create_dir(&files).unwrap();
    for n in 0..6000 {
        std::fs::write(files.join(format!("f{n}.txt")), format!("{n}\n")).unwrap();
    }
    git_output(f.dir.path(), &["add", "."]);
    git_output(f.dir.path(), &["commit", "-qm", "many files"]);
    f
}

fn stamping_git(tools: &Path, adds: &Path, slow: &Path, slow_began: &Path) -> Git {
    wrapped_git(
        tools,
        &format!(
            "if [ \"$1\" = worktree ] && [ \"$2\" = add ]; then date +%s%N >> '{adds}'; fi\n\
             if [ \"$1\" = checkout ] && [ \"$2\" = --force ] && [ -e '{slow}' ]; then date +%s%N >> '{began}'; sleep 2; fi\n\
             exec \"$REAL\" \"$@\"",
            adds = adds.display(),
            slow = slow.display(),
            began = slow_began.display()
        ),
    )
}

#[tokio::test]
async fn g2d_a_spawn_with_a_free_spare_starts_claude_within_300_ms() {
    log_to_stderr();
    let tools = tempfile::tempdir().unwrap();
    let (adds, started) = (tools.path().join("adds"), tools.path().join("started"));
    let git = stamping_git(
        tools.path(),
        &adds,
        &tools.path().join("slow"),
        &tools.path().join("began"),
    );
    let f = big_project(
        &format!("date +%s%N > '{}'; exit 0", started.display()),
        git,
    );
    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;
    assert_eq!(ready(&f).len(), 1);
    std::fs::remove_file(&adds).unwrap();

    let node = spawn_in(&f, f.dir.path(), None).await.unwrap();
    until_holds("claude started", || !lines(&started).is_empty()).await;

    let mine = format!("spawn_trace id={} stage=", node.id);
    let seen = logged();
    let ms: u64 = ["plan", "take", "branch", "exec"]
        .iter()
        .map(|stage| {
            let line = seen
                .iter()
                .find(|line| line.contains(&format!("{mine}{stage} ms=")))
                .unwrap_or_else(|| panic!("no {stage} line: {seen:?}"));
            line.rsplit("ms=")
                .next()
                .unwrap()
                .trim()
                .parse::<u64>()
                .unwrap()
        })
        .sum();
    assert!(ms <= 300, "the stages took {ms} ms: {seen:?}");
    let began = lines(&started)[0].parse::<u128>().unwrap();
    assert!(
        lines(&adds)
            .iter()
            .all(|at| at.parse::<u128>().unwrap() > began),
        "no `git worktree add` before the exec"
    );
}

#[tokio::test]
async fn g2d_the_spare_refills_after_the_exec_without_a_lock() {
    let tools = tempfile::tempdir().unwrap();
    let (adds, slow, began) = (
        tools.path().join("adds"),
        tools.path().join("slow"),
        tools.path().join("began"),
    );
    let git = stamping_git(tools.path(), &adds, &slow, &began);
    let f = Fixture::in_git_project("sleep 30", git);
    std::fs::remove_file(f.dir.path().join(".roundup/spare.json")).unwrap();
    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;
    std::fs::write(&slow, "").unwrap();
    std::fs::remove_file(&adds).unwrap();

    let first = spawn_in(&f, f.dir.path(), None).await.unwrap();
    until_holds("the refill's checkout began", || began.exists()).await;
    assert!(ready(&f).is_empty(), "the next Spare is not ready yet");

    let at = Instant::now();
    let second = spawn_in(&f, f.dir.path(), None).await.unwrap();
    assert!(
        at.elapsed() < Duration::from_millis(1500),
        "a spawn waited on the refill's checkout"
    );
    assert_ne!(
        first.worktree().unwrap().path,
        second.worktree().unwrap().path
    );
    assert!(PathBuf::from(second.worktree().unwrap().path).is_dir());
    until_holds("the refill ended", || ready(&f).len() == 1).await;
}

#[tokio::test]
async fn g2d_a_spawn_during_the_refill_falls_back_to_g2() {
    let tools = tempfile::tempdir().unwrap();
    let (adds, slow, began) = (
        tools.path().join("adds"),
        tools.path().join("slow"),
        tools.path().join("began"),
    );
    let git = stamping_git(tools.path(), &adds, &slow, &began);
    let f = Fixture::in_git_project("sleep 30", git);
    std::fs::remove_file(f.dir.path().join(".roundup/spare.json")).unwrap();
    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;
    std::fs::write(&slow, "").unwrap();
    spawn_in(&f, f.dir.path(), None).await.unwrap();
    until_holds("the refill's checkout began", || began.exists()).await;
    std::fs::remove_file(&adds).ok();

    let node = spawn_in(&f, f.dir.path(), None).await.unwrap();

    let path = PathBuf::from(node.worktree().unwrap().path);
    assert!(path.join("a.txt").is_file() || path.read_dir().unwrap().next().is_some());
    assert_eq!(lines(&adds).len(), 1, "the fallback ran `git worktree add`");
}

#[tokio::test]
async fn g2d_each_stage_logs_a_spawn_trace_line() {
    log_to_stderr();
    let (f, _) = kept(None, None);
    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;

    let node = spawn_in(&f, f.dir.path(), None).await.unwrap();

    let mine = format!("spawn_trace id={} stage=", node.id);
    let seen = logged();
    for stage in ["plan", "branch", "take", "exec"] {
        let n = seen
            .iter()
            .filter(|line| line.contains(&format!("{mine}{stage} ms=")))
            .count();
        assert_eq!(n, 1, "{stage}: {seen:?}");
    }
}

#[tokio::test]
async fn g2f_a_spawn_that_fails_after_taking_a_spare_refills_the_pool() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    std::fs::remove_file(f.dir.path().join(".roundup/spare.json")).unwrap();
    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;
    assert_eq!(ready(&f).len(), 1);
    let branches = super::git_state(f.dir.path()).0;
    std::fs::remove_file(f.dir.path().join(".roundup/rup")).unwrap();

    f.spawn(None, None).await.unwrap_err();

    assert!(f.tree().await.is_empty());
    assert_eq!(super::git_state(f.dir.path()).0, branches);
    assert!(!f.dir.path().join(".roundup/worktrees/agent-1").exists());
    assert_eq!(
        super::git_output(f.dir.path(), &["for-each-ref", "refs/roundup/provisioning"]),
        ""
    );
    until_holds("the pool holds a Spare again", || ready(&f).len() == 1).await;
}

#[tokio::test]
async fn g2f_a_failed_spawn_makes_no_spare_when_none_is_kept() {
    let wrapper = tempfile::tempdir().unwrap();
    let f = Fixture::in_git_project("sleep 30", super::failing_git(wrapper.path()));
    set_worktrees(&f, true, None).await;

    f.spawn(None, None).await.unwrap_err();
    tokio::time::sleep(Duration::from_millis(500)).await;

    assert!(!f.dir.path().join(".roundup/spares").exists());
}

#[tokio::test]
async fn g2d_a_spawn_with_worktrees_off_logs_one_trace_line_per_stage() {
    log_to_stderr();
    let (f, _) = kept(None, None);
    set_worktrees(&f, false, None).await;

    let node = spawn_in(&f, f.dir.path(), None).await.unwrap();

    let mine = format!("spawn_trace id={} stage=", node.id);
    let seen = logged();
    for (stage, want) in [
        ("plan", 1),
        ("exec", 1),
        ("take", 0),
        ("add", 0),
        ("branch", 0),
    ] {
        let n = seen
            .iter()
            .filter(|line| line.contains(&format!("{mine}{stage} ms=")))
            .count();
        assert_eq!(n, want, "{stage}: {seen:?}");
    }
}
