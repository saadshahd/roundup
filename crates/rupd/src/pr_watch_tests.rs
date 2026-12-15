use super::*;
use crate::github::tests::{FAKE, fake_gh};

#[derive(Default)]
struct Fake {
    notes: Mutex<Vec<(String, String)>>,
    fail: Mutex<bool>,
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
    fn keep(&self, _: BTreeMap<String, (PrNeed, u32)>) {}
    fn agent_ids(&self) -> Option<Vec<String>> {
        None
    }
}

fn gh(body: &str) -> (tempfile::TempDir, tempfile::TempDir) {
    let bin = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), body)));
    (bin, project)
}

fn reads(bin: &tempfile::TempDir) -> usize {
    std::fs::read_to_string(bin.path().join("gh.argv"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.starts_with("pr list --state open"))
        .count()
}

fn answer(number: u32, head: &str, state: &str, checks: &str) -> String {
    format!(
        "echo '[{{\"number\":{number},\"headRefOid\":\"{head}\",\"mergeStateStatus\":\"{state}\",\"statusCheckRollup\":{checks}}}]'"
    )
}

fn watches(project: &tempfile::TempDir) -> PrWatches {
    PrWatches::open(project.path().join("pr_watch.json"))
}

const FAILED: &str = r#"[{"__typename":"CheckRun","name":"rules","conclusion":"FAILURE"}]"#;

#[test]
fn a10171a_a_repeat_keeps_one_watch() {
    let project = tempfile::tempdir().unwrap();
    let set = watches(&project);
    set.watching(7, "w", None);
    set.watching(7, "other", None);
    assert_eq!(
        set.all(),
        vec![Watch {
            number: 7,
            owner: Some("w".into()),
            door: None,
            state: None,
            head: None
        }]
    );
}

#[test]
fn a10171a_a_restart_keeps_the_watch() {
    let project = tempfile::tempdir().unwrap();
    watches(&project).watching(7, "w", Some("d".into()));
    assert_eq!(watches(&project).all()[0].door.as_deref(), Some("d"));
}

#[tokio::test]
async fn a10171a_a_merged_pr_drops_its_watch_with_no_note() {
    let (_bin, project) = gh("echo '[]'");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(set.all().is_empty());
    assert!(host.notes.lock().is_empty());
}

#[tokio::test]
async fn a10171b_no_watch_runs_no_gh() {
    let (bin, project) = gh("echo '[]'");
    let (bus, _) = (rpc::Bus::default(), ());
    let task = tokio::spawn(watch(
        Arc::new(watches(&project)),
        Arc::new(Fake::default()),
        project.path().to_owned(),
        Duration::from_millis(10),
        bus.subscribe(),
    ));
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(reads(&bin), 0);
    task.abort();
}

#[tokio::test]
async fn a10171b_ten_watches_cost_one_read_a_minute() {
    let (bin, project) = gh("echo '[]'");
    let set = Arc::new(watches(&project));
    for n in 1..=10 {
        set.watching(n, "w", None);
    }
    let bus = rpc::Bus::default();
    let task = tokio::spawn(watch(
        Arc::clone(&set),
        Arc::new(Fake::default()),
        project.path().to_owned(),
        Duration::from_secs(60),
        bus.subscribe(),
    ));
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(reads(&bin), 1);
    task.abort();
}

#[tokio::test]
async fn a10171b_a_failed_read_changes_no_watch_and_sends_nothing() {
    let (_bin, project) = gh("echo 'gh: boom' >&2; exit 1");
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(set.all().len(), 1);
    assert_eq!(set.all()[0].state, None);
    assert!(host.notes.lock().is_empty());
}

#[tokio::test]
async fn a10171c_a_dirty_pr_sends_its_owner_one_note_naming_number_state_and_check() {
    let (_bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    let notes = host.notes.lock().clone();
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].0, "w");
    assert!(notes[0].1.contains("#7") && notes[0].1.contains("conflicts"));
    assert!(notes[0].1.len() <= 300);

    let (_bin, project) = gh(&answer(8, "h1", "CLEAN", FAILED));
    let set = watches(&project);
    set.watching(8, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    let body = host.notes.lock()[0].1.clone();
    assert!(body.contains("#8") && body.contains("check failed") && body.contains("rules"));
}

#[tokio::test]
async fn a10171c_a_second_read_of_the_same_head_sends_none() {
    let (_bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 1);
}

#[tokio::test]
async fn a10171c_a_new_head_or_state_sends_one_more() {
    let (bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), &answer(7, "h2", "DIRTY", "[]"))));
    round(&set, project.path(), &host).await;
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), &answer(7, "h2", "BEHIND", "[]"))));
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 3);
}

#[tokio::test]
async fn a10171c_a_clean_pr_clears_the_state_so_the_next_dirty_sends() {
    let (bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), &answer(7, "h1", "CLEAN", "[]"))));
    round(&set, project.path(), &host).await;
    assert_eq!(set.all()[0].state, None);
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), &answer(7, "h1", "DIRTY", "[]"))));
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 2);
}

#[tokio::test]
async fn a10171c_a_clean_pr_sends_nothing() {
    let (_bin, project) = gh(&answer(7, "h1", "CLEAN", "[]"));
    let set = watches(&project);
    set.watching(7, "w", None);
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
    assert!(set.needs().is_empty());
}

#[tokio::test]
async fn a10171d_an_ended_owners_dirty_pr_notes_its_door() {
    let (_bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    set.hand_off(|owner| owner == "w");
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock()[0].0, "d");
}

#[tokio::test]
async fn a10171d_the_handoff_repeats_no_note_already_sent() {
    let (_bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", Some("d".into()));
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    set.hand_off(|owner| owner == "w");
    round(&set, project.path(), &host).await;
    assert_eq!(host.notes.lock().len(), 1);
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
async fn a10171d_no_door_means_no_note() {
    let (_bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", None);
    set.hand_off(|owner| owner == "w");
    let host = Fake::default();
    round(&set, project.path(), &host).await;
    assert!(host.notes.lock().is_empty());
    assert!(set.needs().is_empty());
}

#[tokio::test]
async fn a10171e_a_clean_pr_shows_none_and_a_dirty_one_names_its_need() {
    let (bin, project) = gh(&answer(7, "h1", "DIRTY", "[]"));
    let set = watches(&project);
    set.watching(7, "w", None);
    round(&set, project.path(), &Fake::default()).await;
    assert_eq!(set.needs()["w"], (PrNeed::Conflicts, 7));
    FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), &answer(7, "h1", "CLEAN", "[]"))));
    round(&set, project.path(), &Fake::default()).await;
    assert!(set.needs().is_empty());
}
