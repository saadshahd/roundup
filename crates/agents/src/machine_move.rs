use std::path::{Path, PathBuf};

use contracts::agent::{NodeKind, RailNode};
use rpc::{RpcError, code};

use crate::claude_code::Launcher;
use crate::worktree::{Carry, Git, Provision, Worktree, map_cwd};

pub struct Conversation<'a> {
    pub session: &'a str,
    pub cwd: &'a Path,
}

pub struct Carried {
    pub worktree: Worktree,
    pub cwd: PathBuf,
    plan: Provision,
    transcript: Option<PathBuf>,
    to: Option<String>,
    left: (Worktree, Carry),
}

pub(crate) fn refusal(node: &RailNode, saved: bool, to: Option<&str>) -> Option<RpcError> {
    let claude = crate::models::adapter(node.engine().as_deref()).ok()
        == Some(crate::models::Adapter::ClaudeCode);
    let why = if node.kind() != NodeKind::Agent {
        "only an Agent moves"
    } else if node.worktree().is_none() {
        "an Agent with no Worktree stays where it is"
    } else if !claude {
        "only a Claude Code Agent moves"
    } else if !saved {
        "the Agent has no saved conversation"
    } else if node.machine().as_deref() == to {
        "the Agent is already there"
    } else {
        return None;
    };
    Some(RpcError::new(
        code::INVALID_PARAMS,
        format!("cannot_move: {why}"),
    ))
}

fn failed(what: &str, err: impl std::fmt::Display) -> RpcError {
    RpcError::new(code::INTERNAL, format!("move_failed: {what}: {err}"))
}

pub fn carry(
    git: &Git,
    launcher: &Launcher,
    project: &Path,
    id: &str,
    (from, worktree): (Option<String>, &Worktree),
    conversation: &Conversation<'_>,
    to: Option<String>,
) -> Result<Carried, RpcError> {
    let (at_a, _) = git.at(worktree.location.as_ref(), project);
    let title = format!("Move to {}", to.as_deref().unwrap_or("This Mac"));
    let pushed = at_a.carry(worktree, &title)?;
    let records = match transcript_on(git, launcher, from, conversation) {
        Ok(records) => records,
        Err(err) => {
            at_a.uncarry(worktree, &pushed);
            return Err(err);
        }
    };
    let mut plan = match git.plan_moved(project, to.clone(), id, &worktree.branch) {
        Ok(plan) => plan,
        Err(err) => {
            at_a.uncarry(worktree, &pushed);
            return Err(err);
        }
    };
    plan.worktree.base.clone_from(&worktree.base);
    let mut carried = Carried {
        cwd: PathBuf::new(),
        worktree: plan.worktree.clone(),
        plan,
        transcript: None,
        to,
        left: (worktree.clone(), pushed),
    };
    let placed = carried.provision(git, project).and_then(|()| {
        carried.cwd = map_cwd(&worktree.path, conversation.cwd, &carried.worktree.path)
            .map_or_else(
                || carried.worktree.path.clone(),
                |cwd| cwd.components().collect(),
            );
        carried.place(git, launcher, conversation.session, &records)
    });
    match placed {
        Ok(transcript) => Ok(Carried {
            transcript: Some(transcript),
            ..carried
        }),
        Err(err) => {
            carried.undo(git, project);
            Err(err)
        }
    }
}

fn transcript_on(
    git: &Git,
    launcher: &Launcher,
    machine: Option<String>,
    conversation: &Conversation<'_>,
) -> Result<Vec<u8>, RpcError> {
    if machine.is_none() {
        return launcher.record_conversation(conversation.cwd, conversation.session);
    }
    let there = git.on(machine);
    let home = there.home().map_err(|err| failed("home", err))?;
    let cwd = there
        .real_path(conversation.cwd)
        .unwrap_or_else(|_| conversation.cwd.to_owned());
    let path = launcher.transcript_under(&home, &cwd, conversation.session)?;
    there
        .read_file(&path)
        .map(String::into_bytes)
        .map_err(|err| failed("transcript read", err))
}

impl Carried {
    fn provision(&mut self, git: &Git, project: &Path) -> Result<(), RpcError> {
        let (there, repo) = git.at(self.plan.worktree.location.as_ref(), project);
        self.worktree = there.provision(&repo, &self.plan)?;
        Ok(())
    }

    fn place(
        &self,
        git: &Git,
        launcher: &Launcher,
        session: &str,
        records: &[u8],
    ) -> Result<PathBuf, RpcError> {
        if self.to.is_none() {
            return launcher.place_conversation(&self.cwd, session, records);
        }
        let there = git.on(self.to.clone());
        let home = there.home().map_err(|err| failed("home", err))?;
        let cwd = there
            .real_path(&self.cwd)
            .map_err(|err| failed("cwd", err))?;
        let path = launcher.transcript_under(&home, &cwd, session)?;
        there
            .write_file(&path, records)
            .map_err(|err| failed("transcript write", err))?;
        Ok(path)
    }

    pub(crate) fn keep(&self, git: &Git, project: &Path) -> Result<(), RpcError> {
        let (there, repo) = git.at(self.plan.worktree.location.as_ref(), project);
        there.finish(&repo, &self.plan)
    }

    pub(crate) fn undo(&self, git: &Git, project: &Path) {
        let (at_a, _) = git.at(self.left.0.location.as_ref(), project);
        at_a.uncarry(&self.left.0, &self.left.1);
        let (there, repo) = git.at(self.plan.worktree.location.as_ref(), project);
        if let Err(err) = there.recover(&repo, &self.plan) {
            log::warn!("agents: could not remove the moved Worktree: {err}");
        }
        if let Some(transcript) = &self.transcript
            && let Err(err) = git.on(self.to.clone()).remove_file(transcript)
        {
            log::warn!("agents: could not remove the moved transcript: {err}");
        }
    }
}

pub(crate) fn drop_left(
    git: &Git,
    launcher: &Launcher,
    project: &Path,
    (from, worktree): (Option<&str>, &Worktree),
    conversation: &Conversation<'_>,
) -> Result<(), RpcError> {
    let (there, repo) = git.at(worktree.location.as_ref(), project);
    there.discard(&repo, worktree)?;
    if from.is_none() {
        let path = launcher.conversation_path(conversation.cwd, conversation.session)?;
        std::fs::remove_file(&path).map_err(|err| failed("transcript removal", err))?;
    }
    Ok(())
}

use crate::core::here;

impl crate::Agents {
    pub(crate) async fn agent_move(
        &self,
        ctx: &rpc::Ctx,
        p: contracts::agent::MoveToMachineParams,
    ) -> Result<RailNode, RpcError> {
        let (id, to) = (p.id.as_str(), p.machine);
        if ctx.actor.kind != contracts::ActorKind::User {
            return Err(RpcError::forbidden("only the user moves an Agent"));
        }
        let agent = crate::rail::agent_id(id)?;
        let (from, worktree, (session, saved_cwd)) = {
            let target = to.clone();
            self.shared
                .on_core(here!(), move |shared| -> Result<_, RpcError> {
                    let rail = shared.rail();
                    let node = rail.node(agent)?;
                    let saved = rail.conversation(agent)?;
                    if let Some(refused) = refusal(&node, saved.is_some(), target.as_deref()) {
                        return Err(refused);
                    }
                    let worktree = rail.worktree_of(&node)?;
                    match (worktree, saved) {
                        (Some(worktree), Some(saved)) => Ok((node.machine(), worktree, saved)),
                        _ => Err(RpcError::internal("the Agent changed while it moved")),
                    }
                })
                .await?
        };
        if let Some(machine) = &to {
            self.shared.terminals.require_reachable(machine).await?;
        }
        self.shared.stop(ctx.actor.clone(), id).await?;
        let (git, launcher, project) = (
            self.shared.git.clone(),
            self.launcher.clone(),
            self.project_dir().to_owned(),
        );
        let (moved_id, moved_from, moved_worktree, moved_session, moved_cwd) = (
            id.to_owned(),
            from.clone(),
            worktree.clone(),
            session.clone(),
            PathBuf::from(&saved_cwd),
        );
        let carried = crate::lane::unlaned()
            .joined(move || {
                carry(
                    &git,
                    &launcher,
                    &project,
                    &moved_id,
                    (moved_from, &moved_worktree),
                    &Conversation {
                        session: &moved_session,
                        cwd: &moved_cwd,
                    },
                    to,
                )
            })
            .await
            .map_err(RpcError::internal)??;
        let (target, placed, at) = (
            carried.to.clone(),
            carried.worktree.clone(),
            carried.cwd.to_string_lossy().into_owned(),
        );
        self.shared
            .on_core(here!(), move |shared| {
                shared
                    .rail()
                    .move_to(agent, target.as_deref(), &placed, &at)
            })
            .await?;
        ctx.emit(contracts::EventData::RailChanged);
        let resumed = self.resume(ctx, id, None, None).await;
        let (git, launcher, project) = (
            self.shared.git.clone(),
            self.launcher.clone(),
            self.project_dir().to_owned(),
        );
        let node = match resumed {
            Ok(node) => node,
            Err(err) => {
                let (back, spot, cwd) = (from.clone(), worktree.clone(), saved_cwd.clone());
                self.shared
                    .on_core(here!(), move |shared| {
                        shared.rail().move_to(agent, back.as_deref(), &spot, &cwd)
                    })
                    .await?;
                ctx.emit(contracts::EventData::RailChanged);
                crate::lane::unlaned()
                    .joined(move || carried.undo(&git, &project))
                    .await
                    .map_err(RpcError::internal)?;
                return Err(err);
            }
        };
        crate::lane::unlaned()
            .joined(move || {
                let cwd = PathBuf::from(&saved_cwd);
                let conversation = Conversation {
                    session: &session,
                    cwd: &cwd,
                };
                carried.keep(&git, &project).and_then(|()| {
                    drop_left(
                        &git,
                        &launcher,
                        &project,
                        (from.as_deref(), &worktree),
                        &conversation,
                    )
                })
            })
            .await
            .map_err(RpcError::internal)?
            .unwrap_or_else(|err| {
                log::warn!("agents: {id} moved, but what it left was not dropped: {err}")
            });
        Self::touch_rail(ctx, id)?;
        Ok(node)
    }
}

#[cfg(test)]
#[path = "machine_move_tests.rs"]
mod tests;
