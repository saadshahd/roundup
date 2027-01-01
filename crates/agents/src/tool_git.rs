use std::collections::HashSet;
use std::path::Path;

use super::*;
use crate::agent;
use crate::core::here;
use crate::hooks::Shell;

#[derive(Default)]
pub(super) struct ToolGit {
    pub(super) start: Option<(std::path::PathBuf, String)>,
    pub(super) shell: ShellRead,
}

#[derive(Default)]
pub(super) enum ShellRead {
    #[default]
    Nothing,
    Listed(crate::worktree::Before),
    Changed(Vec<String>),
}

pub(super) struct ToolGitPlan {
    git: crate::worktree::Git,
    paths: Vec<String>,
    shell: Option<Shell>,
    cwd: String,
    edits: Vec<String>,
    starts: crate::worktree::Starts,
    before: Option<(crate::worktree::Before, u64)>,
    others: HashSet<String>,
}

impl ToolGitPlan {
    pub(super) fn read(self) -> ToolGit {
        let Self {
            git,
            paths,
            shell,
            cwd,
            edits,
            starts,
            before,
            others,
        } = self;
        let start = paths
            .iter()
            .find(|path| {
                !starts
                    .iter()
                    .any(|(top, _)| Path::new(path).starts_with(top))
            })
            .and_then(|path| git.start_of(path));
        let shell = match (shell, before) {
            (Some(Shell::Started), _) => {
                ShellRead::Listed(git.list_before(Path::new(&cwd), &edits))
            }
            (Some(Shell::Ended), Some((before, _))) => {
                let mut changed = git.changed_since(&before);
                changed.retain(|path| !others.contains(path));
                ShellRead::Changed(changed)
            }
            _ => ShellRead::Nothing,
        };
        ToolGit { start, shell }
    }
}

impl Shared {
    pub(super) fn read_tool_git(&self, id: &str, payload: &serde_json::Value) -> ToolGit {
        let writes = crate::hooks::writes(payload);
        if writes.shell.is_some() {
            self.watch_project();
        }
        crate::core::State::of(self)
            .plan_tool_git(id, writes)
            .map(ToolGitPlan::read)
            .unwrap_or_default()
    }

    pub(super) async fn read_tool_git_in_lane(
        self: &Arc<Self>,
        id: &str,
        payload: &serde_json::Value,
    ) -> ToolGit {
        let writes = crate::hooks::writes(payload);
        if writes.shell.is_some() {
            self.watch_project();
        }
        let key = id.to_owned();
        let plan = self
            .on_state(here!(), move |state| state.plan_tool_git(&key, writes))
            .await;
        match plan {
            Some(plan) => crate::lane::git().blocking(move || plan.read()).await,
            None => ToolGit::default(),
        }
    }

    pub(super) fn own_shell_call(agent_facts: &mut agent::Facts, read: ShellRead) {
        match read {
            ShellRead::Nothing => {}
            ShellRead::Listed(before) => {
                for (top, head) in &before.starts {
                    agent_facts.start_at(top.clone(), head.clone());
                }
                agent_facts.before = Some((before, agent::last_write()));
            }
            ShellRead::Changed(paths) => {
                for path in paths {
                    agent_facts.record(path);
                }
            }
        }
    }

    pub(super) fn keep_shell_read(
        runs: &mut crate::rail_view::RunsGuard<'_>,
        id: &str,
        tool_git: ToolGit,
    ) {
        if let Some(agent) = runs.agent_mut(id) {
            Self::own_shell_call(&mut agent.facts, tool_git.shell);
        }
    }
}

impl crate::core::State<'_> {
    fn plan_tool_git(&self, id: &str, writes: crate::hooks::Writes) -> Option<ToolGitPlan> {
        if writes.paths.is_empty() && writes.shell.is_none() {
            return None;
        }
        let (cwd, edits, starts, before, others) = {
            let mut runs = self.runs();
            let (cwd, edits, starts, take_before) = {
                let agent = runs.agent(id)?;
                let Slot::Running(run) = &agent.slot else {
                    return None;
                };
                (
                    run.cwd().to_owned(),
                    agent.facts.edits(),
                    agent.facts.starts.clone(),
                    writes.shell == Some(Shell::Ended) && agent.facts.before.is_some(),
                )
            };
            let before = if take_before {
                runs.agent_mut(id)?.facts.before.take()
            } else {
                None
            };
            let others: HashSet<String> = before
                .as_ref()
                .map(|(_, since)| {
                    let me = crate::id::AgentId::parse(id);
                    runs.iter()
                        .filter(|(other, _)| Some(**other) != me)
                        .flat_map(|(_, other)| other.facts.written_after(*since))
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            (cwd, edits, starts, before, others)
        };
        Some(ToolGitPlan {
            git: self.shared().git.clone(),
            paths: writes.paths,
            shell: writes.shell,
            cwd,
            edits,
            starts,
            before,
            others,
        })
    }
}
