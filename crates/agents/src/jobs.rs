use super::*;
use crate::core::here;
use contracts::agent::SpawnRole;
use std::collections::HashMap;
use tokio::time::Instant;

pub struct QuietTimes {
    pub blocked: Duration,
    pub reported_job: Duration,
    pub delegated: Duration,
    pub standing: Duration,
}

pub const QUIET_TIMES: QuietTimes = QuietTimes {
    blocked: Duration::from_secs(30 * 60),
    reported_job: Duration::from_secs(10 * 60),
    delegated: Duration::from_secs(30 * 60),
    standing: Duration::from_secs(90 * 60),
};

pub const TYPED_RECENTLY: Duration = Duration::from_secs(10 * 60);

fn quiet_time(kind: Kind, role: Option<SpawnRole>, open: bool) -> Duration {
    match (kind, role) {
        (Kind::Blocked, _) => QUIET_TIMES.blocked,
        (_, Some(SpawnRole::Job)) if !open => QUIET_TIMES.reported_job,
        (_, Some(_)) => QUIET_TIMES.delegated,
        (_, None) => QUIET_TIMES.standing,
    }
}

#[derive(Default)]
pub struct IdleWatch {
    seen: HashMap<String, (i64, Instant)>,
}

impl IdleWatch {
    fn note(&mut self, since: HashMap<String, i64>, now: Instant) {
        self.seen = since
            .into_iter()
            .map(|(id, since)| {
                let known = self.seen.get(&id).filter(|(known, _)| *known == since);
                let from = known.map_or(now, |(_, from)| *from);
                (id, (since, from))
            })
            .collect();
    }

    fn restart(&mut self, id: &str, now: Instant) {
        if let Some((_, from)) = self.seen.get_mut(id) {
            *from = now;
        }
    }

    fn is_due(&self, id: &str, rest: Rest, quiet: Duration, now: Instant) -> bool {
        let Some((_, from)) = self.seen.get(id) else {
            return false;
        };
        let from = rest.typed.map_or(*from, |typed| typed.max(*from));
        now.duration_since(from) >= quiet
            && rest
                .typed_beside
                .is_none_or(|typed| now.duration_since(typed) >= TYPED_RECENTLY)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenJob {
    pub id: String,
    pub name: String,
    pub attempt: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobStop {
    pub id: String,
    pub agent: String,
    pub attempt: String,
}

pub(crate) fn prompt_holds_text(lines: &[String]) -> bool {
    lines
        .iter()
        .rev()
        .find_map(|line| {
            let row = line.trim_start_matches(['│', ' ']);
            row.strip_prefix(['>', '❯']).map(|typed| {
                typed
                    .trim_end_matches(['│', ' '])
                    .chars()
                    .any(|c| !c.is_whitespace())
            })
        })
        .unwrap_or(false)
}

pub(crate) fn prompt_row_empty(lines: &[String]) -> bool {
    lines
        .iter()
        .any(|line| line.trim_start_matches(['│', ' ']).starts_with(['>', '❯']))
        && !prompt_holds_text(lines)
}

impl Shared {
    pub(crate) fn on_a_new_line_after_typing(&self, terminal: &str, mut bytes: Vec<u8>) -> Vec<u8> {
        if self
            .terminals
            .read_screen(terminal, None)
            .is_ok_and(|screen| prompt_holds_text(&screen.lines))
        {
            bytes.insert(0, b'\n');
        }
        bytes
    }
}

impl Agents {
    pub async fn is_door(&self, id: &str) -> bool {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| state.shared().is_door(&id))
            .await
    }

    pub fn is_door_now(&self, id: &str) -> bool {
        self.shared.is_door(id)
    }

    pub async fn order_text(&self, id: &str) -> Option<String> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                let node = crate::rail::agent_id(&id)
                    .ok()
                    .and_then(|id| state.rail().node(id).ok())?;
                node.work().map(|order| crate::order::steer(&order, None))
            })
            .await
    }

    pub fn in_reach(&self, door: &str, job: &str) -> bool {
        self.shared
            .reach(door)
            .is_ok_and(|reach| reach.contains(job))
    }

    pub fn open_jobs(
        &self,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Result<Vec<OpenJob>, RpcError> {
        open_jobs_in(&self.shared, reported_attempts)
    }

    pub async fn open_jobs_on_core(
        &self,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError> + Send + 'static,
    ) -> Result<Vec<OpenJob>, RpcError> {
        self.shared
            .on_state(here!(), move |state| {
                open_jobs_in(state.shared(), reported_attempts)
            })
            .await
    }

    pub async fn is_open_job(
        &self,
        id: &str,
        attempt: &str,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Result<bool, RpcError> {
        let wire = id.to_owned();
        let job = self
            .shared
            .on_state(here!(), move |state| -> Result<bool, RpcError> {
                let Ok(agent_id) = crate::rail::agent_id(&wire) else {
                    return Ok(false);
                };
                Ok(state.rail().role(agent_id)? == Some(SpawnRole::Job))
            })
            .await?;
        if !job {
            return Ok(false);
        }
        Ok(!reported_attempts(id)?
            .iter()
            .any(|reported| reported == attempt))
    }
}

fn open_jobs_in(
    shared: &Shared,
    reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
) -> Result<Vec<OpenJob>, RpcError> {
    let rail = shared.rail();
    let mut open = Vec::new();
    for node in rail.tree()? {
        if rail.role(crate::rail::agent_id(&node.id)?)? != Some(SpawnRole::Job) {
            continue;
        }
        let attempt = node
            .attempt()
            .map(|attempt| attempt.to_string())
            .unwrap_or_default();
        if !reported_attempts(&node.id)?.contains(&attempt) {
            open.push(OpenJob {
                id: node.base.id,
                name: node.base.name,
                attempt,
            });
        }
    }
    Ok(open)
}

impl Agents {
    pub async fn mark_cut_off(
        &self,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError> + Send + 'static,
    ) -> Result<(), RpcError> {
        self.shared
            .on_state(here!(), move |state| -> Result<(), RpcError> {
                let mut rail = state.rail();
                let runs = state.runs();
                let mut cut = Vec::new();
                for node in rail.tree()? {
                    if rail.role(crate::rail::agent_id(&node.id)?)? != Some(SpawnRole::Job) {
                        continue;
                    }
                    let attempt = node
                        .attempt()
                        .map(|attempt| attempt.to_string())
                        .unwrap_or_default();
                    if reported_attempts(&node.id)?.contains(&attempt) {
                        continue;
                    }
                    if matches!(
                        runs.slot(&node.id),
                        Some(Slot::Running(run)) if !run.ended()
                            && run.view().status.as_ref().is_some_and(|s| s.kind == Kind::Working)
                    ) {
                        cut.push(node.id.clone());
                    }
                }
                drop(runs);
                rail.mark_cut_off(&cut)?;
                Ok(())
            })
            .await
    }

    pub fn idle_stop(
        &self,
        id: &str,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Result<Option<JobStop>, RpcError> {
        Ok(self
            .open_jobs(reported_attempts)?
            .into_iter()
            .find(|job| job.id == id)
            .map(|job| JobStop {
                id: format!("{}:{}:unreported", job.id, job.attempt),
                agent: job.id,
                attempt: job.attempt,
            }))
    }

    pub async fn sleep_quiet_agents<Coming>(
        &self,
        watch: &mut IdleWatch,
        now: Instant,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
        has_message_coming: impl Fn(String) -> Coming,
    ) -> Result<Vec<String>, RpcError>
    where
        Coming: Future<Output = Result<bool, RpcError>>,
    {
        let open: Vec<String> = self
            .open_jobs(&reported_attempts)?
            .into_iter()
            .map(|job| job.id)
            .collect();
        let (since, resting) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let rail = state.rail();
                let runs = state.runs();
                let mut since = HashMap::new();
                let mut resting = Vec::new();
                for node in rail.tree()? {
                    let Some(agent) = runs.agent(&node.id) else {
                        continue;
                    };
                    let Slot::Running(run) = &agent.slot else {
                        continue;
                    };
                    if let Some(status) = &run.view().status {
                        since.insert(node.id.clone(), status.since);
                    }
                    if let Some(rest) = state.shared().rest(&node, run, &agent.facts) {
                        let role = rail
                            .role(crate::rail::agent_id(&node.id)?)?
                            .or_else(|| node.mode_prompt().map(|_| SpawnRole::Mode));
                        let quiet = quiet_time(rest.kind, role, open.contains(&node.id));
                        resting.push((node.id.clone(), run.terminal_id().to_owned(), rest, quiet));
                    }
                }
                Ok((since, resting))
            })
            .await?;
        watch.note(since, now);
        let mut slept = Vec::new();
        for (id, terminal, rest, quiet) in resting {
            if !watch.is_due(&id, rest, quiet, now) || has_message_coming(id.clone()).await? {
                continue;
            }
            if !self.shared.at_empty_prompt(&terminal) {
                watch.restart(&id, now);
                continue;
            }
            match self.shared.put_to_sleep(&id, rest).await {
                Ok(()) => slept.push(id),
                Err(err) => log::warn!("agents: could not put {id} to sleep: {err}"),
            }
        }
        Ok(slept)
    }
}
