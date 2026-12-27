use super::*;
use crate::github::tests::{FAKE, fake_gh};

#[derive(Default)]
struct Fake {
    notes: Mutex<Vec<(String, String)>>,
    fail: Mutex<bool>,
    worktree: Mutex<Vec<(String, u64)>>,
    door: Option<String>,
    github: Arc<GithubWait>,
    now: std::sync::atomic::AtomicU64,
    linked: Mutex<Vec<(u32, u32)>>,
    heard: Mutex<Vec<(u32, PrReport)>>,
}

#[async_trait::async_trait]
impl Host for Fake {
    async fn note(&self, to: &str, body: &str) -> Result<(), RpcError> {
        if *self.fail.lock() {
            return Err(RpcError::internal("no"));
        }
        self.notes.lock().push((to.into(), body.into()));
        Ok(())
    }
    fn github_wait(&self) -> (Arc<GithubWait>, u64) {
        (
            Arc::clone(&self.github),
            self.now.load(std::sync::atomic::Ordering::SeqCst),
        )
    }
    fn keep(&self, _: BTreeMap<String, (PrNeed, u32)>) {}
    fn agent_ids(&self) -> Option<Vec<String>> {
        None
    }
    fn worktree_prs(&self) -> Vec<(String, u64)> {
        self.worktree.lock().clone()
    }
    fn door_of(&self, _: &str) -> Option<String> {
        self.door.clone()
    }
    fn open_prs(&self) -> Vec<u32> {
        self.linked.lock().iter().map(|(pr, _)| *pr).collect()
    }
    fn linked(&self, number: u32) -> Vec<u32> {
        let linked = self.linked.lock();
        linked
            .iter()
            .filter(|(pr, _)| *pr == number)
            .map(|(_, todo)| *todo)
            .collect()
    }
    async fn hear(&self, hear: &Hear) {
        self.heard.lock().push((hear.todo, hear.report.clone()));
    }
}

const FAKE_GH: &str = r#"d=$(dirname "$0")
case "$*" in
  */pulls/*/reviews*) f=$d/reviews;;
  */pulls/*) f=$d/pull;;
  */check-runs*) f=$d/runs;;
  */status) f=$d/statuses;;
  */rules/branches/*) f=$d/rules;;
  *) exit 1;;
esac
[ -f "$d/broken" ] && exit 1
[ -f "$d/refuse" ] && { cat "$d/refuse"; exit 1; }
tag="\"$(cksum < "$f" | cut -d' ' -f1)\""
case "$*" in *"If-None-Match: $tag"*) printf 'HTTP/2.0 304 Not Modified\r\n\r\n'; exit 1;; esac
printf 'HTTP/2.0 200 OK\r\nEtag: %s\r\n\r\n' "$tag"
cat "$f""#;

fn gh() -> (tempfile::TempDir, tempfile::TempDir) {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), FAKE_GH)));
    put(&bin, "statuses", r#"{"statuses":[]}"#);
    put(&bin, "rules", "[]");
    put(&bin, "runs", r#"{"check_runs":[]}"#);
    put(&bin, "reviews", "[]");
    (bin, project)
}

fn put(bin: &tempfile::TempDir, name: &str, body: &str) {
    let path = bin.path().join(name);
    std::fs::write(&path, body).unwrap();
    let _ = std::fs::remove_file(bin.path().join("broken"));
}

fn pull(bin: &tempfile::TempDir, head: &str, draft: bool, state: &str) {
    put(
        bin,
        "pull",
        &format!(
            r#"{{"number":7,"state":"open","draft":{draft},"html_url":"https://x/7","head":{{"ref":"b","sha":"{head}"}},"base":{{"ref":"main","sha":"m"}},"mergeable_state":"{state}"}}"#
        ),
    );
}

fn runs(bin: &tempfile::TempDir, items: &[(&str, &str, &str)]) {
    let runs: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(id, (name, status, conclusion))| {
            let conclusion = if conclusion.is_empty() {
                "null".to_owned()
            } else {
                format!("\"{conclusion}\"")
            };
            format!(
                r#"{{"id":{id},"name":"{name}","status":"{status}","conclusion":{conclusion},"html_url":"https://ci/{name}"}}"#
            )
        })
        .collect();
    put(
        bin,
        "runs",
        &format!(r#"{{"check_runs":[{}]}}"#, runs.join(",")),
    );
}

fn require(bin: &tempfile::TempDir, names: &[&str]) {
    let checks: Vec<String> = names
        .iter()
        .map(|n| format!(r#"{{"context":"{n}"}}"#))
        .collect();
    put(
        bin,
        "rules",
        &format!(
            r#"[{{"type":"required_status_checks","parameters":{{"required_status_checks":[{}]}}}}]"#,
            checks.join(",")
        ),
    );
}

fn calls(bin: &tempfile::TempDir, needle: &str) -> usize {
    std::fs::read_to_string(bin.path().join("gh.argv"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains(needle))
        .count()
}

fn watches(project: &tempfile::TempDir) -> PrWatches {
    PrWatches::open(project.path().join("pr_watch.json"))
}

fn failing(bin: &tempfile::TempDir, head: &str) {
    pull(bin, head, false, "clean");
    runs(bin, &[("a", "completed", "failure")]);
}

async fn three_failing_heads(
    set: &PrWatches,
    bin: &tempfile::TempDir,
    project: &tempfile::TempDir,
    host: &Fake,
) {
    for head in ["aaaaaaa1", "bbbbbbb2", "ccccccc3"] {
        failing(bin, head);
        round(set, project.path(), host).await;
    }
}

#[test]
fn a10171a_a_repeat_keeps_one_watch() {
    let project = tempfile::tempdir().unwrap();
    let set = watches(&project);
    set.watching(7, "w", None);
    set.watching(7, "other", None);
    assert_eq!(set.all().len(), 1);
    assert_eq!(set.all()[0].owner.as_deref(), Some("w"));
}

#[test]
fn a10171a_a_restart_keeps_the_watch() {
    let project = tempfile::tempdir().unwrap();
    watches(&project).watching(7, "w", Some("d".into()));
    assert_eq!(watches(&project).all()[0].door.as_deref(), Some("d"));
}

#[tokio::test]
async fn a10171a_a_merged_pr_drops_its_watch_with_no_note() {
    let (bin, project) = gh();
    put(
        &bin,
        "pull",
        r#"{"number":7,"state":"closed","html_url":"https://x/7","head":{"ref":"b","sha":"h"},"base":{"ref":"main","sha":"m"}}"#,
    );
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(set.all().is_empty());
    assert!(host.notes.lock().is_empty());
}

#[tokio::test]
async fn a10171b_no_watch_runs_no_gh() {
    let (bin, project) = gh();
    let bus = rpc::Bus::default();
    let task = tokio::spawn(watch(
        Arc::new(watches(&project)),
        Arc::new(Fake::default()),
        project.path().to_owned(),
        Duration::from_millis(10),
        bus.subscribe(),
    ));
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(calls(&bin, "api"), 0);
    task.abort();
}

#[tokio::test]
async fn a10240b_a_read_sends_if_none_match_and_a_304_changes_nothing() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "dirty");
    runs(&bin, &[]);
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(calls(&bin, "If-None-Match"), 0);
    let before = set.all();
    round(&set, project.path(), &host).await;
    assert!(calls(&bin, "If-None-Match") >= 1);
    assert_eq!(set.all(), before);
    assert_eq!(host.notes.lock().len(), 1);
}

#[tokio::test]
async fn a10240b_a_failed_read_changes_no_watch_and_sends_nothing() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "dirty");
    std::fs::write(bin.path().join("broken"), "").unwrap();
    let set = watches(&project);
    set.watching(7, "w", None);
    let before = set.all();
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(set.all(), before);
    assert!(host.notes.lock().is_empty());
}

#[tokio::test]
async fn a10240b_a_push_or_gh_command_triggers_a_read() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    runs(&bin, &[("a", "completed", "success")]);
    let set = Arc::new(watches(&project));
    set.watching(7, "w", None);
    let bus = rpc::Bus::default();
    let task = tokio::spawn(watch(
        Arc::clone(&set),
        Arc::new(Fake::default()),
        project.path().to_owned(),
        Duration::from_secs(3600),
        bus.subscribe(),
    ));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let settled = calls(&bin, "api");
    assert!(settled > 0);
    bus.emit(
        Actor::daemon(),
        EventData::AgentWorktreeState(Box::new(contracts::agent::WorktreeStateEvent {
            id: "w".into(),
            state: serde_json::from_value(json!({"ahead":0,"behind":0,"dirty":false})).unwrap(),
        })),
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(calls(&bin, "api") > settled);
    task.abort();
}

#[tokio::test]
async fn kc12244c_unlock_runs_a_paused_check_read_once_within_10s() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    runs(&bin, &[("a", "completed", "success")]);
    let set = Arc::new(watches(&project));
    set.watching(7, "w", None);
    let state = agents::keychain::stand_in(true);
    let bus = rpc::Bus::default();
    tokio::time::pause();
    let task = tokio::spawn(watch(
        Arc::clone(&set),
        Arc::new(Fake::default()),
        project.path().to_owned(),
        Duration::from_secs(3600),
        bus.subscribe(),
    ));
    for _ in 0..30 {
        tokio::time::advance(Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
        std::thread::park_timeout(Duration::from_millis(10));
    }
    assert_eq!(calls(&bin, "api"), 0);
    state.set_locked(false);
    for _ in 0..10 {
        tokio::time::advance(Duration::from_secs(1)).await;
        tokio::task::yield_now().await;
    }
    let started = std::time::Instant::now();
    while calls(&bin, "rules") == 0 {
        assert!(started.elapsed() < Duration::from_secs(20));
        tokio::task::yield_now().await;
        std::thread::park_timeout(Duration::from_millis(10));
    }
    assert_eq!(calls(&bin, "pulls/7"), 1);
    task.abort();
}

#[tokio::test]
async fn a10240b_a_pending_check_reads_every_minute() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    runs(&bin, &[("a", "in_progress", "")]);
    let set = Arc::new(watches(&project));
    set.watching(7, "w", None);
    let bus = rpc::Bus::default();
    let task = tokio::spawn(watch(
        Arc::clone(&set),
        Arc::new(Fake::default()),
        project.path().to_owned(),
        Duration::from_millis(100),
        bus.subscribe(),
    ));
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(calls(&bin, "pulls/7") >= 4);
    task.abort();
}

#[tokio::test]
async fn a10240b_a_settled_pr_spawns_no_gh_over_ten_minutes() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    runs(&bin, &[("a", "completed", "success")]);
    let set = Arc::new(watches(&project));
    set.watching(7, "w", None);
    let bus = rpc::Bus::default();
    tokio::time::pause();
    let task = tokio::spawn(watch(
        Arc::clone(&set),
        Arc::new(Fake::default()),
        project.path().to_owned(),
        Duration::from_secs(60),
        bus.subscribe(),
    ));
    tokio::time::sleep(Duration::from_millis(200)).await;
    let settled = calls(&bin, "api");
    assert!(settled > 0);
    for _ in 0..40 {
        tokio::time::advance(Duration::from_secs(15)).await;
        tokio::task::yield_now().await;
    }
    assert_eq!(calls(&bin, "api"), settled);
    task.abort();
}

#[tokio::test]
async fn a10240a_a_gh_opened_pr_is_watched_without_a_changes_read() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "dirty");
    let set = watches(&project);
    let host = Fake {
        door: Some("d".into()),
        ..Fake::default()
    };
    host.worktree.lock().push(("w".into(), 7));
    round(&set, project.path(), &host).await;
    assert_eq!(set.all()[0].owner.as_deref(), Some("w"));
    assert_eq!(set.all()[0].door.as_deref(), Some("d"));
    assert_eq!(host.notes.lock()[0].0, "w");
}

#[tokio::test]
async fn a10240a_a_draft_stays_quiet_until_ready() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    pull(&bin, "h1", true, "dirty");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
    assert_eq!(calls(&bin, "check-runs"), 0);
    failing(&bin, "h1");
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 1);
}

#[tokio::test]
async fn a10240a_a_door_registered_watch_is_read_the_same_way() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let set = watches(&project);
    set.watching(7, "d", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock()[0].0, "d");
}

#[tokio::test]
async fn a10240c_a_failure_waits_for_the_running_required_check_then_sends_one_batched_note() {
    let (bin, project) = gh();
    pull(&bin, "abcdef0123", false, "clean");
    require(&bin, &["a", "b", "c"]);
    runs(
        &bin,
        &[
            ("a", "completed", "failure"),
            ("b", "in_progress", ""),
            ("c", "completed", "timed_out"),
        ],
    );
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
    runs(
        &bin,
        &[
            ("a", "completed", "failure"),
            ("b", "completed", "success"),
            ("c", "completed", "timed_out"),
        ],
    );
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    let notes = host.notes.lock().clone();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].0, "w");
}

#[tokio::test]
async fn a10240c_the_note_names_sha_every_check_conclusion_and_url() {
    let (bin, project) = gh();
    pull(&bin, "abcdef0123", false, "clean");
    runs(
        &bin,
        &[
            ("a", "completed", "failure"),
            ("c", "completed", "timed_out"),
        ],
    );
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    let body = host.notes.lock()[0].1.clone();
    for part in [
        "#7",
        "abcdef0",
        "a: failure https://ci/a",
        "c: timed_out https://ci/c",
    ] {
        assert!(body.contains(part), "{part} in {body}");
    }
    assert!(!body.contains("abcdef01"));
}

#[tokio::test]
async fn a10240c_an_optional_check_failure_is_ignored() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    require(&bin, &["a"]);
    runs(
        &bin,
        &[
            ("a", "completed", "success"),
            ("lint", "completed", "failure"),
        ],
    );
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
}

#[tokio::test]
async fn a10240c_no_branch_rules_falls_back_to_all_checks() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 1);
}

#[tokio::test]
async fn a10240c_no_log_is_fetched() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let set = watches(&project);
    set.watching(7, "w", None);
    round(&set, project.path(), &Fake::default()).await;
    assert_eq!(calls(&bin, "log"), 0);
    assert_eq!(calls(&bin, "jobs"), 0);
}

#[tokio::test]
async fn a10240d_three_failing_heads_stop_routing_mark_the_row_and_escalate_once() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    let host = Fake::default();
    three_failing_heads(&set, &bin, &project, &host).await;
    failing(&bin, "ddddddd4");
    round(&set, project.path(), &host).await;
    let notes = host.notes.lock().clone();
    assert_eq!(notes.iter().filter(|(to, _)| to == "w").count(), 2);
    let door: Vec<_> = notes.iter().filter(|(to, _)| to == "d").collect();
    assert_eq!(door.len(), 1);
    for part in ["#7", "aaaaaaa", "bbbbbbb", "ccccccc"] {
        assert!(door[0].1.contains(part));
    }
    assert_eq!(set.needs()["w"], (PrNeed::CheckFailed, 7));
}

#[tokio::test]
async fn a10240d_a_cancelled_old_run_burns_no_attempt() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    let host = Fake::default();
    for head in ["h1", "h2", "h3", "h4"] {
        pull(&bin, head, false, "clean");
        runs(&bin, &[("a", "completed", "cancelled")]);
        round(&set, project.path(), &host).await;
    }
    assert!(host.notes.lock().is_empty());
    assert!(set.needs().is_empty());
}

#[tokio::test]
async fn a10240d_a_repeat_read_of_one_head_burns_none() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    let host = Fake::default();
    for _ in 0..4 {
        round(&set, project.path(), &host).await;
    }
    assert_eq!(host.notes.lock().len(), 1);
    assert!(set.needs().is_empty() || !set.capped("w"));
}

#[tokio::test]
async fn a10240d_no_distinct_door_sends_no_escalation() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "d", Some("d".into()));
    let host = Fake::default();
    three_failing_heads(&set, &bin, &project, &host).await;
    assert_eq!(host.notes.lock().len(), 2);
    assert!(
        host.notes
            .lock()
            .iter()
            .all(|(_, body)| !body.contains("no more check notes"))
    );
    assert_eq!(set.needs()["d"], (PrNeed::CheckFailed, 7));
}

#[tokio::test]
async fn a10240e_a_green_pass_resets_the_count() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    let host = Fake::default();
    for head in ["h1", "h2"] {
        failing(&bin, head);
        round(&set, project.path(), &host).await;
    }
    pull(&bin, "h3", false, "clean");
    runs(&bin, &[("a", "completed", "success")]);
    round(&set, project.path(), &host).await;
    three_failing_heads(&set, &bin, &project, &host).await;
    assert_eq!(
        host.notes.lock().iter().filter(|(to, _)| to == "w").count(),
        4
    );
}

fn user_message(to: &str, from: Actor) -> EventData {
    EventData::MessageSent(Box::new(
        serde_json::from_value(json!({
            "id": 1, "from": from, "to": to, "kind": "note", "body": "x",
            "at": 0, "replyTo": null, "status": "pending", "reason": null
        }))
        .unwrap(),
    ))
}

#[tokio::test]
async fn a10240e_a_user_message_resets_a_capped_pr() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    let host = Fake::default();
    three_failing_heads(&set, &bin, &project, &host).await;
    assert!(set.capped("w"));
    let data = user_message("w", Actor::user());
    set.reset(steered(&data, &set).unwrap());
    assert!(!set.capped("w") && set.needs().is_empty());
    failing(&bin, "eeeeeee5");
    round(&set, project.path(), &host).await;
    assert_eq!(
        host.notes.lock().iter().filter(|(to, _)| to == "w").count(),
        3
    );
}

#[tokio::test]
async fn a10240e_a_user_prompt_resets_a_capped_pr() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    three_failing_heads(&set, &bin, &project, &Fake::default()).await;
    let working = EventData::AgentStatus(Box::new(
        serde_json::from_value(json!({
            "id": "w", "attempt": "1", "status_revision": "1",
            "status": {"kind": "working", "label": "", "since": 0, "finished": "0"}
        }))
        .unwrap(),
    ));
    assert_eq!(steered(&working, &set), Some("w"));
    set.reset("w");
    assert!(!set.capped("w"));
    assert_eq!(steered(&working, &set), None);
}

#[test]
fn a10240e_a_note_from_the_daemon_resets_nothing() {
    let project = tempfile::tempdir().unwrap();
    let set = watches(&project);
    let data = user_message("w", Actor::daemon());
    assert_eq!(steered(&data, &set), None);
}

#[tokio::test]
async fn a10240f_a_handed_off_capped_pr_marks_the_door_node() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    three_failing_heads(&set, &bin, &project, &Fake::default()).await;
    set.hand_off(|owner| owner == "w");
    assert_eq!(set.needs()["d"], (PrNeed::CheckFailed, 7));
}

#[tokio::test]
async fn a10171c_a_dirty_pr_sends_its_owner_one_note_naming_number_and_state() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "dirty");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    let notes = host.notes.lock().clone();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].1.contains("#7") && notes[0].1.contains("conflicts"));
    pull(&bin, "h2", false, "behind");
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock()[1].1.contains("behind"));
}

#[tokio::test]
async fn a10171c_a_clean_pr_clears_the_state_so_the_next_dirty_sends() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "dirty");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(set.needs()["w"], (PrNeed::Conflicts, 7));
    pull(&bin, "h1", false, "clean");
    round(&set, project.path(), &host).await;
    assert!(set.needs().is_empty());
    pull(&bin, "h1", false, "dirty");
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 2);
}

#[tokio::test]
async fn snd3_an_unknown_merge_state_repeats_no_note() {
    let (bin, project) = gh();
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    for _ in 0..5 {
        for state in ["dirty", "unknown"] {
            pull(&bin, "h1", false, state);
            round(&set, project.path(), &host).await;
            assert_eq!(set.needs()["w"], (PrNeed::Conflicts, 7));
        }
    }
    assert_eq!(host.notes.lock().len(), 1);
    assert!(set.waiting());
}

#[tokio::test]
async fn a10171d_an_ended_owners_dirty_pr_notes_its_door() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "dirty");
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    set.hand_off(|owner| owner == "w");
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock()[0].0, "d");
}

#[tokio::test]
async fn a10171d_no_door_means_no_note() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "dirty");
    let set = watches(&project);
    set.watching(7, "w", None);
    set.hand_off(|owner| owner == "w");
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
    assert!(set.needs().is_empty());
}

#[test]
fn a10171d_a_done_owner_keeps_its_watch() {
    let done = |kind| {
        EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
            ended: true,
            end: None,
            id: "w".into(),
            attempt: contracts::agent::Ordinal::new(1).unwrap(),
            status_revision: contracts::agent::Ordinal::new(1).unwrap(),
            status: contracts::Status {
                kind,
                label: String::new(),
                since: 0,
                finished: "0".into(),
                waiting: None,
            },
        }))
    };
    assert_eq!(ending(&done(Kind::Done)), None);
    assert_eq!(ending(&done(Kind::Error)), Some("w"));
}

#[tokio::test]
async fn grc2_the_pr_watch_holds_its_reads_until_the_shared_wait_ends() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    put(&bin, "refuse", "HTTP/2.0 429 No\r\n\r\n{}");
    assert!(round(&set, project.path(), &host).await.refused);
    assert!(round(&set, project.path(), &host).await.refused);
    assert_eq!(calls(&bin, "api"), 1);
    std::fs::remove_file(bin.path().join("refuse")).unwrap();
    host.now.store(120, std::sync::atomic::Ordering::SeqCst);
    assert!(!round(&set, project.path(), &host).await.refused);
    assert!(calls(&bin, "api") > 1);
}

fn reviews(bin: &tempfile::TempDir, head: &str, items: &[(&str, &str)]) {
    let rows: Vec<String> = items
        .iter()
        .map(|(user, state)| {
            format!(
                r#"{{"user":{{"login":"{user}"}},"state":"{state}","html_url":"https://r/{user}","commit_id":"{head}"}}"#
            )
        })
        .collect();
    put(bin, "reviews", &format!("[{}]", rows.join(",")));
}

fn ended(bin: &tempfile::TempDir, merged_at: Option<&str>) {
    let merged = merged_at.map_or("null".to_owned(), |at| format!("\"{at}\""));
    put(
        bin,
        "pull",
        &format!(
            r#"{{"number":7,"state":"closed","draft":false,"html_url":"https://x/7","head":{{"ref":"b","sha":"h1"}},"base":{{"ref":"main","sha":"m"}},"mergeable_state":"clean","merged_at":{merged}}}"#
        ),
    );
}

fn linked_host() -> Fake {
    let host = Fake::default();
    host.linked.lock().push((7, 3));
    host
}

#[tokio::test]
async fn hu148_a_change_sends_a_pr_frame_with_every_field() {
    let (bin, project) = gh();
    require(&bin, &["a", "b", "c"]);
    pull(&bin, "h1", false, "clean");
    runs(
        &bin,
        &[
            ("a", "completed", "success"),
            ("b", "completed", "failure"),
            ("c", "in_progress", ""),
        ],
    );
    reviews(&bin, "h1", &[("u", "APPROVED")]);
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let heard = host.heard.lock();
    assert_eq!(heard.len(), 1);
    let (todo, report) = &heard[0];
    assert_eq!(*todo, 3);
    assert_eq!(report.number, 7);
    assert_eq!(report.head, "h1");
    assert_eq!(report.state, PrStanding::Failed);
    assert!(report.approved);
    assert_eq!(report.passed, ["a"]);
    assert_eq!(report.failed.len(), 1);
    assert_eq!(report.failed[0].name, "b");
    assert_eq!(report.failed[0].link, "https://ci/b");
    assert_eq!(report.running, ["c"]);
}

#[tokio::test]
async fn hu148_the_state_is_the_first_that_fits() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    pull(&bin, "h1", false, "dirty");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock()[0].1.state, PrStanding::Conflicts);
    pull(&bin, "h1", false, "behind");
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock()[1].1.state, PrStanding::Behind);
    failing(&bin, "h1");
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock()[2].1.state, PrStanding::Failed);
}

#[tokio::test]
async fn hu148_a_hidden_change_request_keeps_its_link() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    reviews(&bin, "h1", &[("u", "CHANGES_REQUESTED")]);
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let report = host.heard.lock()[0].1.clone();
    assert_eq!(report.state, PrStanding::Failed);
    assert_eq!(report.changes, ["https://r/u"]);
    assert!(!report.approved);
}

#[tokio::test]
async fn hu148_an_unchanged_pr_sends_nothing() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock().len(), 1);
    assert_eq!(host.heard.lock()[0].1.state, PrStanding::Waiting);
    pull(&bin, "h2", false, "clean");
    round(&set, project.path(), &host).await;
    assert_eq!(host.heard.lock().len(), 2);
}

#[tokio::test]
async fn hu148_linking_a_pr_starts_the_one_watch() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    assert!(set.all().is_empty());
    round(&set, project.path(), &host).await;
    assert_eq!(set.all().len(), 1);
    set.watching(7, "agent", None);
    assert_eq!(set.all().len(), 1);
    assert_eq!(set.all()[0].owner.as_deref(), Some("agent"));
}

#[tokio::test]
async fn hu148_the_review_read_is_one_more_call_in_the_round() {
    let (bin, project) = gh();
    pull(&bin, "h1", false, "clean");
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    assert_eq!(calls(&bin, "/reviews"), 1);
    let (alone, plain) = (watches(&tempfile::tempdir().unwrap()), Fake::default());
    alone.watching(7, "agent", None);
    round(&alone, project.path(), &plain).await;
    assert_eq!(calls(&bin, "/reviews"), 1);
}

#[tokio::test]
async fn hu148_an_agents_own_pr_notes_stay() {
    let (bin, project) = gh();
    failing(&bin, "h1");
    let (set, host) = (watches(&project), linked_host());
    set.watching(7, "agent", None);
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 1);
    assert_eq!(host.heard.lock().len(), 1);
    assert_eq!(set.all().len(), 1);
}

#[tokio::test]
async fn hu149_a_merge_and_a_close_send_one_frame() {
    let (bin, project) = gh();
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    {
        let heard = host.heard.lock();
        assert_eq!(heard.len(), 1);
        assert_eq!(heard[0].1.state, PrStanding::Merged);
        assert_eq!(
            heard[0].1.merged_at.as_deref(),
            Some("2026-12-27T10:00:00Z")
        );
    }
    ended(&bin, None);
    let (closed, other) = (watches(&project), linked_host());
    round(&closed, project.path(), &other).await;
    round(&closed, project.path(), &other).await;
    assert_eq!(other.heard.lock().len(), 1);
    assert_eq!(other.heard.lock()[0].1.state, PrStanding::Closed);
}

#[tokio::test]
async fn hu149_merged_carries_time_approval_and_checks() {
    let (bin, project) = gh();
    require(&bin, &["a"]);
    runs(&bin, &[("a", "completed", "success")]);
    reviews(&bin, "h1", &[("u", "APPROVED")]);
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    let (set, host) = (watches(&project), linked_host());
    round(&set, project.path(), &host).await;
    let report = host.heard.lock()[0].1.clone();
    assert!(report.approved);
    assert_eq!(report.passed, ["a"]);
    assert_eq!(report.merged_at.as_deref(), Some("2026-12-27T10:00:00Z"));
}

#[tokio::test]
async fn hu149_an_agents_merged_pr_leaves_the_watch() {
    let (bin, project) = gh();
    ended(&bin, Some("2026-12-27T10:00:00Z"));
    let (set, host) = (watches(&project), Fake::default());
    set.watching(7, "agent", None);
    round(&set, project.path(), &host).await;
    assert!(set.all().is_empty());
    assert!(host.heard.lock().is_empty());
    assert!(host.notes.lock().is_empty());
}
