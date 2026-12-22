use std::collections::HashSet;
use std::path::Path;

use super::*;
use crate::agent;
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

impl Shared {
    pub(super) fn read_tool_git(&self, id: &str, payload: &serde_json::Value) -> ToolGit {
        let writes = crate::hooks::writes(payload);
        if writes.paths.is_empty() && writes.shell.is_none() {
            return ToolGit::default();
        }
        let (cwd, edits, starts, before, others) = {
            let mut runs = self.runs();
            let Some(agent) = runs.agent_mut(id) else {
                return ToolGit::default();
            };
            let Slot::Running(run) = &agent.slot else {
                return ToolGit::default();
            };
            let cwd = run.cwd().to_owned();
            let before = (writes.shell == Some(Shell::Ended))
                .then(|| agent.facts.before.take())
                .flatten();
            let (edits, starts) = (agent.facts.edits(), agent.facts.starts.clone());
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
        let start = writes
            .paths
            .iter()
            .find(|path| {
                !starts
                    .iter()
                    .any(|(top, _)| Path::new(path).starts_with(top))
            })
            .and_then(|path| self.git.start_of(path));
        let shell = match (writes.shell, before) {
            (Some(Shell::Started), _) => {
                ShellRead::Listed(self.git.list_before(Path::new(&cwd), &edits))
            }
            (Some(Shell::Ended), Some((before, _))) => {
                let mut changed = self.git.changed_since(&before);
                changed.retain(|path| !others.contains(path));
                ShellRead::Changed(changed)
            }
            _ => ShellRead::Nothing,
        };
        ToolGit { start, shell }
    }

    pub(super) fn own_shell_call(agent_facts: &mut agent::Facts, read: ShellRead) {
        match read {
            ShellRead::Nothing => {}
            ShellRead::Listed(before) => {
                for (top, head) in &before.starts {
                    if !agent_facts.starts.iter().any(|(each, _)| each == top) {
                        agent_facts.starts.push((top.clone(), head.clone()));
                    }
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
