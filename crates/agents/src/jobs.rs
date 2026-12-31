use super::*;
use crate::core::here;
use contracts::agent::SpawnRole;
use std::collections::HashMap;
use tokio::time::Instant;

pub const IDLE_END_AFTER: Duration = Duration::from_secs(600);

#[derive(Default)]
pub struct IdleWatch {
    seen: HashMap<String, (i64, Instant)>,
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
    fn holds_unsent_input(&self, terminal: &str) -> bool {
        self.shared
            .terminals
            .read_screen(terminal, None)
            .map_or(true, |screen| prompt_holds_text(&screen.lines))
    }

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

    pub async fn end_idle_jobs(
        &self,
        watch: &mut IdleWatch,
        now: Instant,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Result<Vec<String>, RpcError> {
        let open: Vec<String> = self
            .open_jobs(&reported_attempts)?
            .into_iter()
            .map(|job| job.id)
            .collect();
        let mut due = Vec::new();
        let idle = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let rail = state.rail();
                let runs = state.runs();
                let mut idle = Vec::new();
                for node in rail.tree()? {
                    if open.contains(&node.id)
                        || !node.can_resume()
                        || rail.role(crate::rail::agent_id(&node.id)?)? != Some(SpawnRole::Job)
                    {
                        continue;
                    }
                    let Some(Slot::Running(run)) = runs.slot(&node.id) else {
                        continue;
                    };
                    let Some(status) = run.view().status.as_ref().filter(|s| s.kind == Kind::Idle)
                    else {
                        continue;
                    };
                    if run.ended() || run.closing() {
                        continue;
                    }
                    idle.push((node.id.clone(), run.terminal_id().to_owned(), status.since));
                }
                Ok(idle)
            })
            .await?;
        watch
            .seen
            .retain(|id, _| idle.iter().any(|(i, ..)| i == id));
        for (id, terminal, since) in idle {
            let from = match watch.seen.get(&id) {
                Some((seen_since, at)) if *seen_since == since => *at,
                _ => {
                    watch.seen.insert(id.clone(), (since, now));
                    now
                }
            };
            let from = self
                .shared
                .terminals
                .last_user_input(&terminal)
                .map_or(from, |typed| typed.max(from));
            if now.duration_since(from) >= IDLE_END_AFTER {
                if self.holds_unsent_input(&terminal) {
                    watch.seen.insert(id, (since, now));
                    continue;
                }
                due.push(id);
            }
        }
        let mut ended = Vec::new();
        for id in due {
            let end = self
                .shared
                .end_with(
                    Actor::daemon(),
                    &id,
                    crate::ending::Ending::Asleep,
                    RailPublication::Immediate,
                )
                .await;
            match end {
                Ok(()) => ended.push(id),
                Err(err) => log::warn!("agents: could not end idle {id}: {err}"),
            }
        }
        Ok(ended)
    }
}
