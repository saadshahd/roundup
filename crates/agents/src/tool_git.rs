//! OSW1, OSW2, U8041a: the git a tool-call Signal reads, taken before `runs` and `rail` are locked.

use std::path::Path;

use super::*;
use crate::agent;

/// What `Shared::read_tool_git` found for one tool-call Signal.
#[derive(Default)]
pub(super) struct ToolGit {
    /// The checkout and HEAD of a written file no recorded start covers.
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
    /// The git reads a tool-call Signal needs, taken while neither `runs` nor `rail` is locked, so a slow
    /// repository never stalls a Terminal write (the write's caller is found under `runs`). The
    /// Agent's recorded edits and starts are read under `runs` for a moment, git runs after.
    pub(super) fn read_tool_git(&self, id: &str, payload: &serde_json::Value) -> ToolGit {
        let written = claude_code::toolcall::written_path(payload);
        let shell = payload["tool_name"]
            .as_str()
            .is_some_and(claude_code::toolcall::pathless_writer)
            .then(|| payload["hook_event_name"].as_str())
            .flatten()
            .filter(|event| matches!(*event, "PreToolUse" | "PostToolUse" | "PostToolUseFailure"));
        if written.is_none() && shell.is_none() {
            return ToolGit::default();
        }
        let (cwd, edits, starts, before) = {
            let mut runs = self.runs();
            let Some(agent) = runs.agent_mut(id) else {
                return ToolGit::default();
            };
            let Slot::Running(run) = &agent.slot else {
                return ToolGit::default();
            };
            let cwd = run.cwd().to_owned();
            let before = shell
                .filter(|event| *event != "PreToolUse")
                .and_then(|_| agent.facts.before.take());
            (
                cwd,
                agent.facts.edits.clone(),
                agent.facts.starts.clone(),
                before,
            )
        };
        let start = written
            .filter(|path| {
                !starts
                    .iter()
                    .any(|(top, _)| Path::new(path).starts_with(top))
            })
            .and_then(|path| self.git.start_of(&path));
        let shell = match (shell, before) {
            (Some("PreToolUse"), _) => {
                ShellRead::Listed(self.git.list_before(Path::new(&cwd), &edits))
            }
            (Some(_), Some(before)) => ShellRead::Changed(self.git.changed_since(&before)),
            _ => ShellRead::Nothing,
        };
        ToolGit { start, shell }
    }

    /// OSW1, OSW2: the checkouts a shell or REPL call lists when it starts, and the files it owns
    /// when it finishes, as `read_tool_git` read them. The HEAD each checkout stood at is the
    /// Agent's start there (U8041a), recorded before the call can commit.
    pub(super) fn own_shell_call(agent_facts: &mut agent::Facts, read: ShellRead) {
        match read {
            ShellRead::Nothing => {}
            ShellRead::Listed(before) => {
                for (top, head) in &before.starts {
                    if !agent_facts.starts.iter().any(|(each, _)| each == top) {
                        agent_facts.starts.push((top.clone(), head.clone()));
                    }
                }
                agent_facts.before = Some(before);
            }
            ShellRead::Changed(paths) => {
                for path in paths {
                    agent_facts.edits.retain(|each| *each != path);
                    agent_facts.edits.push(path);
                }
            }
        }
    }

    /// OSW5: a shell listing read for a Signal that is then not applied (an earlier Attempt, a
    /// stopping Agent) is still the Agent's, so the call's files are owned, never dropped.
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
