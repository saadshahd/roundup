use std::time::Duration;

use backon::{BackoffBuilder, ExponentialBuilder};
use contracts::{Kind, Status};

use super::*;
use crate::core::here;

const RESUMES: usize = 3;

pub const RESUME_BODY: &str =
    "Your last turn was cut off by a Claude service error. Please continue where you left off.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resume {
    pub(crate) cause: &'static str,
    pub(crate) sent: usize,
    pub(crate) at: Option<i64>,
    awaiting: bool,
    running: bool,
}

fn first_wait() -> Duration {
    super::events::bound_from_env("ROUNDUP_RESUME_DELAY_MS", Duration::from_secs(60))
}

fn delay_ms(sent: usize, now: i64) -> i64 {
    let first = first_wait();
    ExponentialBuilder::default()
        .with_min_delay(first)
        .with_factor(4.0)
        .with_max_delay(first * 16)
        .with_max_times(RESUMES)
        .with_jitter()
        .with_jitter_seed(now as u64)
        .build()
        .nth(sent)
        .map_or(0, |d| d.as_millis() as i64)
}

impl Resume {
    pub(crate) fn view(&self) -> contracts::agent::ResumeWait {
        contracts::agent::ResumeWait { at: self.at }
    }

    fn is_due(&self, now: i64) -> bool {
        self.at.is_some_and(|at| at <= now) && !self.running && !self.awaiting
    }
}

pub(crate) fn fold(entry: &mut Option<Resume>, status: &Status, now: i64) -> bool {
    match status.kind {
        Kind::Error => match claude_code::transient_cause(&status.label) {
            None => entry.take().is_some(),
            Some(cause) => match &mut *entry {
                None => {
                    let at = Some(now + delay_ms(0, now));
                    *entry = Some(Resume {
                        cause,
                        sent: 0,
                        at,
                        awaiting: false,
                        running: false,
                    });
                    true
                }
                Some(entry) if entry.running || entry.awaiting => {
                    entry.running = false;
                    entry.awaiting = false;
                    true
                }
                Some(_) => false,
            },
        },
        Kind::Working => match &mut *entry {
            Some(entry) if entry.awaiting => {
                entry.awaiting = false;
                entry.running = true;
                false
            }
            Some(entry) if entry.running => false,
            Some(_) => entry.take().is_some(),
            None => false,
        },
        _ => entry.take().is_some(),
    }
}

pub(crate) fn take_due<'a, I: ToString + 'a>(
    agents: impl Iterator<Item = (&'a I, &'a mut Option<Resume>)>,
    now: i64,
) -> Vec<String> {
    let mut due = Vec::new();
    for (id, entry) in agents {
        let Some(entry) = entry else { continue };
        let Some(at) = entry.at else { continue };
        if at > now || entry.running || entry.awaiting {
            continue;
        }
        entry.sent += 1;
        entry.awaiting = true;
        entry.at = (entry.sent < RESUMES).then(|| now + delay_ms(entry.sent, now));
        due.push(id.to_string());
    }
    due
}

impl Agents {
    pub async fn take_due_resumes(&self) -> Vec<String> {
        self.shared
            .on_state(here!(), |state| {
                let now = (state.shared().clock)();
                let due = {
                    let mut runs = state.runs();
                    if !runs
                        .values()
                        .any(|agent| agent.facts.resume.as_ref().is_some_and(|e| e.is_due(now)))
                    {
                        return Vec::new();
                    }
                    take_due(
                        runs.iter_mut()
                            .map(|(id, agent)| (id, &mut agent.facts.resume)),
                        now,
                    )
                };
                if !due.is_empty() {
                    state
                        .shared()
                        .bus
                        .emit(Actor::daemon(), EventData::RailChanged);
                }
                due
            })
            .await
    }

    pub async fn withdraw_resume(&self, id: &str) {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                let moved = {
                    let mut runs = state.runs();
                    if !runs.agent(&id).is_some_and(|a| a.facts.resume.is_some()) {
                        return;
                    }
                    runs.agent_mut(&id)
                        .is_some_and(|agent| agent.facts.resume.take().is_some())
                };
                if moved {
                    state
                        .shared()
                        .bus
                        .emit(Actor::daemon(), EventData::RailChanged);
                }
            })
            .await;
    }

    pub async fn until_next_resume(&self) -> Option<Duration> {
        self.shared
            .on_state(here!(), |state| {
                let runs = state.runs();
                let at = runs
                    .values()
                    .filter_map(|agent| agent.facts.resume.as_ref())
                    .filter(|e| !e.running && !e.awaiting)
                    .filter_map(|e| e.at)
                    .min()?;
                Some(Duration::from_millis(
                    (at - (state.shared().clock)()).max(0) as u64,
                ))
            })
            .await
    }

    pub async fn resume_waits(&self) -> HashMap<String, contracts::agent::ResumeWait> {
        self.shared
            .on_state(here!(), |state| {
                state
                    .runs()
                    .iter()
                    .filter_map(|(id, agent)| {
                        Some((id.to_string(), agent.facts.resume.as_ref()?.view()))
                    })
                    .collect()
            })
            .await
    }
}

pub(super) fn resuming(status: &Status, resume: Option<&Resume>) -> Status {
    match (status.kind, resume) {
        (
            Kind::Error,
            Some(Resume {
                cause,
                at,
                awaiting,
                ..
            }),
        ) if at.is_some() || *awaiting => Status {
            kind: Kind::Blocked,
            label: (*cause).to_owned(),
            since: status.since,
            finished: status.finished.clone(),
            waiting: None,
        },
        _ => status.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    const MIN: i64 = 60_000;

    type Table = HashMap<String, Option<Resume>>;

    fn fold_in(table: &mut Table, id: &str, status: &Status, now: i64) -> bool {
        fold(table.entry(id.into()).or_default(), status, now)
    }

    fn due(table: &mut Table, now: i64) -> Vec<String> {
        take_due(table.iter_mut(), now)
    }

    fn withdraw(table: &mut Table, id: &str) -> bool {
        table
            .get_mut(id)
            .is_some_and(|entry| entry.take().is_some())
    }

    fn status(kind: Kind, label: &str) -> Status {
        Status {
            kind,
            label: label.into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        }
    }

    fn overloaded() -> Status {
        status(
            Kind::Error,
            "Claude is overloaded; wait, then send a message to retry.",
        )
    }

    #[test]
    fn u6248b_a_message_cancels_the_rest() {
        let mut table = HashMap::new();
        fold_in(&mut table, "a", &overloaded(), 0);
        let first = table["a"].as_ref().unwrap().at.expect("waiting");
        assert!(withdraw(&mut table, "a"));
        assert!(due(&mut table, first).is_empty());
        assert!(!withdraw(&mut table, "a"));
    }

    #[test]
    fn u6248b_roundup_resumes_after_a_transient_stop_failure() {
        let mut table = HashMap::new();
        assert!(fold_in(&mut table, "a", &overloaded(), 0));
        let first = table["a"].as_ref().unwrap().at.expect("waiting");
        assert!((MIN..=2 * MIN).contains(&first), "1 min, jittered");
        assert!(due(&mut table, first - 1).is_empty());
        let shown = resuming(&overloaded(), table.get("a").and_then(Option::as_ref));
        assert_eq!(
            (shown.kind, shown.label.as_str()),
            (Kind::Blocked, "Claude is overloaded")
        );

        assert_eq!(due(&mut table, first), ["a"]);
        assert!(due(&mut table, first).is_empty(), "one Message per step");
        let second = table["a"].as_ref().unwrap().at.expect("waiting");
        assert!((first + 4 * MIN..=first + 8 * MIN).contains(&second));

        assert!(!fold_in(
            &mut table,
            "a",
            &status(Kind::Working, "working"),
            first
        ));
        assert!(due(&mut table, second).is_empty(), "none while a turn runs");
        assert!(fold_in(&mut table, "a", &overloaded(), first + 1));
        assert_eq!(due(&mut table, second), ["a"]);
        let third = table["a"].as_ref().unwrap().at.expect("waiting");
        assert!((second + 16 * MIN..=second + 32 * MIN).contains(&third));
        fold_in(&mut table, "a", &status(Kind::Working, "working"), second);
        fold_in(&mut table, "a", &overloaded(), second + 1);
        assert_eq!(due(&mut table, third), ["a"]);

        assert_eq!(table["a"].as_ref().unwrap().at, None);
        assert!(due(&mut table, i64::MAX).is_empty(), "never a fourth");
        assert!(!fold_in(
            &mut table,
            "a",
            &status(Kind::Working, "working"),
            third
        ));
        assert!(fold_in(&mut table, "a", &overloaded(), third + 1));
        assert_eq!(
            resuming(&overloaded(), table.get("a").and_then(Option::as_ref)).kind,
            Kind::Error
        );
    }

    #[test]
    fn u6248b_a_turn_a_stop_or_a_user_cancels_the_rest() {
        for kind in [Kind::Working, Kind::Idle, Kind::Done] {
            let mut table = HashMap::new();
            fold_in(&mut table, "a", &overloaded(), 0);
            assert!(fold_in(&mut table, "a", &status(kind, "x"), 1));
            assert!(due(&mut table, i64::MAX).is_empty());
        }
    }

    #[test]
    fn u6248b_other_stop_failures_are_errors_at_once() {
        let mut table = HashMap::new();
        let failed = status(
            Kind::Error,
            "Claude could not sign in; open its Terminal, sign in, then retry.",
        );
        assert!(!fold_in(&mut table, "a", &failed, 0));
        assert!(table.values().all(Option::is_none));
        assert!(due(&mut table, i64::MAX).is_empty());
        assert_eq!(
            resuming(&failed, table.get("a").and_then(Option::as_ref)).kind,
            Kind::Error
        );
    }

    #[tokio::test]
    async fn no_pending_resume_does_not_bump_revision() {
        let (dir, _bus, shared) = crate::store::tests::shared_over_temp_dir(Arc::new(|| 0));
        let id = crate::store::tests::running_agent(&shared, None);
        let agents = crate::store::tests::owner_agents(Arc::clone(&shared), dir.path());
        let moved_before = shared.rail_view.moved.load(Ordering::SeqCst);
        let rev_before = shared.revision();
        assert!(agents.take_due_resumes().await.is_empty());
        agents.withdraw_resume(&id).await;
        assert_eq!(shared.rail_view.moved.load(Ordering::SeqCst), moved_before);
        assert_eq!(shared.revision(), rev_before);
    }
}
