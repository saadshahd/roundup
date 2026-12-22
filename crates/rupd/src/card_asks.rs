use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use contracts::github::State;
use rpc::code;
use tokio::sync::Notify;

pub(crate) const EVERY: Duration = Duration::from_secs(600);

pub(crate) trait Asks: Send + Sync {
    fn open_numbers(&self) -> Vec<u32>;
    fn keep(&self, reads: BTreeMap<u32, bool>);
    fn changed(&self) -> Arc<Notify>;
}

impl Asks for agents::Agents {
    fn open_numbers(&self) -> Vec<u32> {
        self.open_card_numbers()
    }

    fn keep(&self, reads: BTreeMap<u32, bool>) {
        self.keep_card_reads(reads);
    }

    fn changed(&self) -> Arc<Notify> {
        self.card_asks_changed()
    }
}

async fn finished(project: &std::path::Path, number: u32) -> Option<bool> {
    let text = number.to_string();
    match crate::github::issue_in(project, &text).await {
        Ok(issue) => {
            return Some(
                issue.state == State::Merged
                    || issue.state == State::Closed
                        && issue
                            .state_reason
                            .is_some_and(|reason| reason.eq_ignore_ascii_case("completed")),
            );
        }
        Err(err) if err.code == code::NOT_FOUND => {}
        Err(err) => {
            log::debug!("agents: card ask #{number}: {}", err.message);
            return None;
        }
    }
    match crate::github::pr_in(project, &text).await {
        Ok(pr) => Some(pr.state == State::Merged),
        Err(err) if err.code == code::NOT_FOUND => Some(false),
        Err(err) => {
            log::debug!("agents: card ask #{number}: {}", err.message);
            None
        }
    }
}

async fn round(asks: &dyn Asks, project: &std::path::Path, kept: &mut BTreeMap<u32, bool>) {
    let _busy = rpc::busy::pass("card_asks");
    for number in asks.open_numbers() {
        if let Some(read) = finished(project, number).await {
            kept.insert(number, read);
        }
    }
    asks.keep(kept.clone());
}

pub(crate) async fn watch(asks: Arc<dyn Asks>, project: PathBuf, every: Duration) {
    let changed = asks.changed();
    let mut kept = BTreeMap::new();
    loop {
        if asks.open_numbers().is_empty() {
            changed.notified().await;
            continue;
        }
        round(asks.as_ref(), &project, &mut kept).await;
        if asks.open_numbers().is_empty() {
            continue;
        }
        tokio::select! {
            () = changed.notified() => {}
            () = tokio::time::sleep(every) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::github::tests::{FAKE, fake_gh};

    struct Fake {
        numbers: parking_lot::Mutex<Vec<u32>>,
        kept: parking_lot::Mutex<Vec<BTreeMap<u32, bool>>>,
        changed: Arc<Notify>,
        told: Notify,
    }

    impl Asks for Fake {
        fn open_numbers(&self) -> Vec<u32> {
            self.numbers.lock().clone()
        }
        fn keep(&self, reads: BTreeMap<u32, bool>) {
            self.kept.lock().push(reads);
            self.told.notify_one();
        }
        fn changed(&self) -> Arc<Notify> {
            Arc::clone(&self.changed)
        }
    }

    fn fake(numbers: &[u32]) -> Arc<Fake> {
        Arc::new(Fake {
            numbers: parking_lot::Mutex::new(numbers.to_vec()),
            kept: Default::default(),
            changed: Default::default(),
            told: Notify::new(),
        })
    }

    fn gh(body: &str) -> (tempfile::TempDir, tempfile::TempDir) {
        let bin = tempfile::tempdir().unwrap();
        let project = tempfile::tempdir().unwrap();
        FAKE.with(|f| *f.borrow_mut() = Some(fake_gh(bin.path(), body)));
        (bin, project)
    }

    fn argv(bin: &tempfile::TempDir) -> Vec<String> {
        std::fs::read_to_string(bin.path().join("gh.argv"))
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect()
    }

    async fn rounds(asks: &Fake, count: usize) {
        let told = async {
            while asks.kept.lock().len() < count {
                asks.told.notified().await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), told)
            .await
            .expect("the timer told fewer rounds");
    }

    const COMPLETED: &str = r#"{"number":1,"url":"u","title":"T","body":"B","state":"CLOSED","labels":[],"stateReason":"COMPLETED"}"#;

    #[tokio::test]
    async fn a8666b_one_timer_reads_each_number_once_when_a_list_changes_and_every_ten_minutes() {
        let (bin, project) = gh(&format!("echo '{COMPLETED}'"));
        let asks = fake(&[1, 1, 2]);
        let every = Duration::from_millis(600);
        let task = tokio::spawn(watch(asks.clone(), project.path().to_owned(), every));
        rounds(&asks, 1).await;
        let first = argv(&bin);
        assert!(first[0].starts_with("issue view 1 "), "{first:?}");
        tokio::time::sleep(every / 3).await;
        assert_eq!(argv(&bin).len(), 3, "no read before the period");
        rounds(&asks, 2).await;
        asks.changed.notify_one();
        rounds(&asks, 3).await;
        assert_eq!(asks.kept.lock().len(), 3);
        task.abort();
    }

    #[tokio::test]
    async fn a8666b_with_no_open_numbered_ask_the_timer_runs_no_gh() {
        let (bin, project) = gh(&format!("echo '{COMPLETED}'"));
        let asks = fake(&[]);
        let task = tokio::spawn(watch(
            asks.clone(),
            project.path().to_owned(),
            Duration::from_millis(20),
        ));
        tokio::time::sleep(Duration::from_millis(150)).await;
        assert!(argv(&bin).is_empty());
        task.abort();
    }

    #[tokio::test]
    async fn a8666b_a_failed_read_keeps_the_last_state() {
        let (bin, project) = gh(&format!(
            "[ -e \"$0.fail\" ] && {{ echo 'gh: boom' >&2; exit 1; }}; echo '{COMPLETED}'"
        ));
        let asks = fake(&[1]);
        let mut kept = BTreeMap::new();
        round(asks.as_ref(), project.path(), &mut kept).await;
        std::fs::write(bin.path().join("gh.fail"), "").unwrap();
        round(asks.as_ref(), project.path(), &mut kept).await;
        let told = asks.kept.lock().clone();
        assert_eq!(told, vec![BTreeMap::from([(1, true)]); 2]);
    }

    #[tokio::test]
    async fn a8666b_a_not_planned_issue_and_an_unmerged_pr_read_not_finished() {
        let (_bin, project) = gh(
            "if [ \"$1\" = issue ] && [ \"$3\" = 1 ]; then echo '{\"number\":1,\"url\":\"u\",\"title\":\"T\",\"body\":\"B\",\"state\":\"CLOSED\",\"labels\":[],\"stateReason\":\"NOT_PLANNED\"}'; exit 0; fi\n\
             if [ \"$1\" = issue ]; then echo 'gh: Could not resolve to an Issue' >&2; exit 1; fi\n\
             echo '{\"number\":2,\"url\":\"u\",\"title\":\"T\",\"body\":\"B\",\"state\":\"CLOSED\",\"isDraft\":false,\"autoMergeRequest\":null,\"headRefOid\":\"a\",\"mergedAt\":null}'",
        );
        let mut kept = BTreeMap::new();
        let asks = fake(&[1, 2]);
        round(asks.as_ref(), project.path(), &mut kept).await;
        assert_eq!(kept, BTreeMap::from([(1, false), (2, false)]));
    }
}
