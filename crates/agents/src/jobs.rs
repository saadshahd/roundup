use super::*;
use contracts::agent::SpawnRole;
use std::collections::HashMap;
use tokio::time::Instant;

/// ISE8838a: how long a reported Job sits idle, and how long the user's last input counts as use,
/// before the Daemon ends its session.
pub const IDLE_END_AFTER: Duration = Duration::from_secs(600);

/// ISE8838a: when the Daemon first saw each Job idle, under the Daemon's clock.
#[derive(Default)]
pub struct IdleWatch {
    seen: HashMap<String, (i64, Instant)>,
}

/// DCL9: a Job that has not reported in its current Attempt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenJob {
    pub id: String,
    pub name: String,
    pub attempt: String,
}

/// DCL9: the one stop fact of a Job that went idle without reporting. `id` names the Job and its
/// Attempt, so a supervisor that offers it again on a later pass or after a reopen offers the same
/// fact.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JobStop {
    pub id: String,
    pub agent: String,
    pub attempt: String,
}

/// ISE8838b(d): whether the last prompt row of a Claude Code screen holds text the user has not
/// sent. A row is the prompt when, past its box border, it opens with `>` or `❯`.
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

/// TS13: whether a Claude Code screen shows a prompt row with nothing typed on it.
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
    /// ISE8838b(d): the Daemon reads the Terminal's prompt row; a screen it cannot read counts as
    /// unsent input, since ending the session would lose it.
    fn holds_unsent_input(&self, terminal: &str) -> bool {
        self.shared
            .terminals
            .read_screen(terminal, None)
            .map_or(true, |screen| prompt_holds_text(&screen.lines))
    }

    /// DCL8: whether `id` is a Door (a Workstream), the one receiver whose Start carries the snapshot.
    pub fn is_door(&self, id: &str) -> bool {
        crate::rail::agent_id(id)
            .and_then(|id| self.shared.rail().node(id))
            .is_ok_and(|node| node.kind() == contracts::agent::NodeKind::Workstream)
    }

    pub fn order_text(&self, id: &str) -> Option<String> {
        let node = crate::rail::agent_id(id)
            .ok()
            .and_then(|id| self.shared.rail().node(id).ok())?;
        node.work().map(|order| crate::order::steer(&order, None))
    }

    /// DCR3: whether `job` is in the Reach of `door` (M7).
    pub fn in_reach(&self, door: &str, job: &str) -> bool {
        self.shared
            .reach(door)
            .is_ok_and(|reach| reach.contains(job))
    }

    /// DCL9: every Job whose current Attempt has no report, as the Door's open-Job snapshot.
    /// `reported_attempts` gives the Attempt of each retained report of an Agent; a question
    /// is no report, and a report of an earlier Attempt does not close this one. Reads stored
    /// records only: it starts nothing.
    pub fn open_jobs(
        &self,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Result<Vec<OpenJob>, RpcError> {
        let rail = self.shared.rail();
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

    /// RC8901h: whether one Agent is an open Job (role `Job` with no report of `attempt`),
    /// without listing the whole Rail.
    pub fn is_open_job(
        &self,
        id: &str,
        attempt: &str,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Result<bool, RpcError> {
        let rail = self.shared.rail();
        let Ok(agent_id) = crate::rail::agent_id(id) else {
            return Ok(false);
        };
        if rail.role(agent_id)? != Some(SpawnRole::Job) {
            return Ok(false);
        }
        drop(rail);
        Ok(!reported_attempts(id)?
            .iter()
            .any(|reported| reported == attempt))
    }

    /// DCR1: on a quit, before any program ends, record each open Job that is mid-turn as cut
    /// off. A Job that reported, went idle without a report, or was stopped is finished.
    pub fn mark_cut_off(
        &self,
        reported_attempts: impl Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Result<(), RpcError> {
        let cut: Vec<String> = self
            .open_jobs(reported_attempts)?
            .into_iter()
            .map(|job| job.id)
            .filter(|id| {
                matches!(
                    self.shared.runs().slot(id),
                    Some(Slot::Running(run)) if !run.ended()
                        && run.view().status.as_ref().is_some_and(|s| s.kind == Kind::Working)
                )
            })
            .collect();
        self.shared.rail().mark_cut_off(&cut)?;
        Ok(())
    }

    /// DCL9: what an idle `id` leaves the Door. A Job without a report of its current Attempt
    /// is a stop fact; a Consult's idle is rest, and so is an Agent that has no role.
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

    /// ISE8838a, ISE8838b: end each reported Job whose session has been idle for `IDLE_END_AFTER`
    /// at `now`, counted from the later of its Status change and the user's last input. A
    /// Consult, a Door, a working or waiting Agent and an Open Job are never ended. Answers the
    /// ids it ended.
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
        let mut idle = Vec::new();
        {
            let rail = self.shared.rail();
            let runs = self.shared.runs();
            for node in rail.tree()? {
                if open.contains(&node.id)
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
        }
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
                    crate::ending::Ending::Idle,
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
