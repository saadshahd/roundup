use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::*;
use crate::agent;
use crate::core::here;
use crate::hooks::Shell;

#[derive(Default)]
pub(super) struct ToolGit {
    pub(super) start: Option<(std::path::PathBuf, String)>,
    pub(super) shell: ShellRead,
    pub(super) pre: Vec<(String, Option<crate::worktree::Side>)>,
    pub(super) changes: Vec<crate::worktree::ChangeWrite>,
    pub(super) keeper: Option<crate::rail::Keeper>,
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
    project: PathBuf,
    keeper: Option<crate::rail::Keeper>,
    ahead: Vec<String>,
    pre: HashMap<String, Option<crate::worktree::Side>>,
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
            project,
            keeper,
            ahead,
            mut pre,
        } = self;
        let start = paths
            .iter()
            .find(|path| {
                !starts
                    .iter()
                    .any(|(top, _)| Path::new(path).starts_with(top))
            })
            .and_then(|path| git.start_of(path));
        let mut starts = starts;
        starts.extend(start.clone());
        let mut changes = Vec::new();
        let shell = match (shell, before) {
            (Some(Shell::Started), _) => {
                let mut listed = git.list_before(Path::new(&cwd), &edits);
                if keeper.is_some() {
                    git.mark_before(&mut listed);
                }
                ShellRead::Listed(listed)
            }
            (Some(Shell::Ended), Some((before, _))) => {
                let mut changed = git.changed_since(&before);
                changed.retain(|path| !others.contains(path));
                if keeper.is_some() {
                    changes = git.shell_writes(&project, &before, &changed, &others);
                }
                ShellRead::Changed(changed)
            }
            _ => ShellRead::Nothing,
        };
        let pre_read = match keeper {
            Some(_) => ahead
                .iter()
                .filter_map(|path| Some((path.clone(), git.file_pre(&project, path)?)))
                .collect(),
            None => Vec::new(),
        };
        if keeper.is_some() {
            changes.extend(
                paths
                    .iter()
                    .filter_map(|path| git.file_write(&project, path, pre.remove(path), &starts)),
            );
            if let Some(keeper) = &keeper {
                for change in &changes {
                    let _ = git.add_changes(&change.repo, &keeper.workstream, &change.stored());
                }
            }
        }
        ToolGit {
            start,
            shell,
            pre: pre_read,
            changes,
            keeper,
        }
    }
}

impl Shared {
    pub(super) fn hand_off_on_end(
        later: &mut Vec<crate::events::Job>,
        id: &str,
        kind: contracts::common::Kind,
    ) {
        use contracts::common::Kind;
        if matches!(kind, Kind::Idle | Kind::Done | Kind::Error) {
            Self::hand_off_later(later, id);
        }
    }

    pub(super) fn hand_off_later(later: &mut Vec<crate::events::Job>, id: &str) {
        let ended = id.to_owned();
        later.push(Box::new(move |shared| {
            crate::core::State::of(shared).hand_off_changes(&[ended]);
            Ok(())
        }));
    }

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
    pub(super) fn hand_off_changes(&self, agents: &[String]) {
        let handed = self.rail().hand_off(agents);
        match handed {
            Ok(0) => {}
            Ok(_) => self.settle_changes(),
            Err(err) => log::warn!("agents: could not hand off changes: {err}"),
        }
    }

    pub(super) fn settle_changes(&self) {
        crate::changes_fill::count_changes(&self.rail(), &self.shared().git);
    }

    fn plan_tool_git(&self, id: &str, writes: crate::hooks::Writes) -> Option<ToolGitPlan> {
        if writes.paths.is_empty() && writes.before.is_empty() && writes.shell.is_none() {
            return None;
        }
        let keeper =
            crate::id::AgentId::parse(id).and_then(|agent| self.rail().changes_keeper(agent));
        let mut pre = HashMap::new();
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
            if keeper.is_some() {
                let facts = &mut runs.agent_mut(id)?.facts;
                for path in &writes.paths {
                    if let Some(side) = facts.pre.remove(path) {
                        pre.insert(path.clone(), side);
                    }
                }
            }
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
            project: self.shared().project_dir.clone(),
            keeper,
            ahead: writes.before,
            pre,
        })
    }

    pub(super) fn keep_writes(&self, id: &str, tool_git: &mut ToolGit) {
        let pre = std::mem::take(&mut tool_git.pre);
        if !pre.is_empty()
            && let Some(agent) = self.runs().agent_mut(id)
        {
            if agent.facts.pre.len() > 256 {
                agent.facts.pre.clear();
            }
            agent.facts.pre.extend(pre);
        }
        let Some(keeper) = tool_git.keeper.as_ref() else {
            return;
        };
        let rail = self.rail();
        for change in std::mem::take(&mut tool_git.changes) {
            let blob =
                |side: &Option<crate::worktree::Side>| side.as_ref().map(|side| side.blob.clone());
            let (before, after) = (blob(&change.before), blob(&change.after));
            let written = crate::rail::Written {
                repo: &change.repo.display().to_string(),
                checkout: &change.top.display().to_string(),
                path: &change.path,
                before: before.as_deref(),
                after: after.as_deref(),
                too_large: change.too_large(),
            };
            if let Err(err) = rail.note_change(keeper, &written) {
                log::warn!(
                    "agents: {id}: could not record change to {}: {err}",
                    change.path
                );
            }
        }
        if keeper.workstream == keeper.agent {
            drop(rail);
            self.hand_off_changes(std::slice::from_ref(&keeper.agent));
        }
    }
}
