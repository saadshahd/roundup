use contracts::agent::{Place, RailNode};
use contracts::project::{ImportCommitParams, ImportDiscoverParams, ImportPeriod, ImportSelection};

use super::*;
use crate::core::here;
use crate::rail::{CiLink, Rail};

const SWITCH: &str = "continueCiOnMac";

pub(crate) fn switched_on(rail: &Rail, dir: &Option<String>) -> Result<bool, RpcError> {
    let Some(dir) = dir.as_deref() else {
        return Ok(false);
    };
    Ok(rail.get_extension_on(dir)?
        && rail.get_extension_settings(dir)?.get(SWITCH) == Some(&Value::Bool(true)))
}

impl Agents {
    pub(crate) async fn continue_ci(&self, ctx: &Ctx, id: &str) -> Result<RailNode, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not continue a CI Agent",
            ));
        }
        let agent = crate::rail::agent_id(id)?;
        let (link, on) = self
            .shared
            .on_core(here!(), move |shared| {
                let rail = shared.rail();
                let Some(link) = rail.ci_link(agent)? else {
                    return Ok::<_, RpcError>(None);
                };
                let on = switched_on(&rail, &link.dir)?;
                Ok(Some((link, on)))
            })
            .await?
            .ok_or_else(|| RpcError::conflict(format!("{id} is no CI Agent")))?;
        if !on {
            return Err(RpcError::forbidden(
                "Continue here is off in this Project's settings",
            ));
        }
        self.stop_ci(ctx, id, &link).await?;
        let agent = self.bring_in(ctx, &link).await?;
        self.resume(ctx, &agent, None, None).await
    }

    async fn bring_in(&self, ctx: &Ctx, link: &CiLink) -> Result<String, RpcError> {
        let Place::GithubCi { branch, .. } = &link.place;
        let project = self.project_dir().to_owned();
        let (git, fetched_in, fetched_branch, key) = (
            self.shared.git.bounded(),
            project.clone(),
            branch.clone(),
            link.agent.clone(),
        );
        let (session, records) = crate::lane::unlaned()
            .joined(move || git.fetch_ci_continue(&fetched_in, &fetched_branch, &key))
            .await
            .map_err(RpcError::internal)??;
        let placed = self
            .launcher
            .place_conversation(&project, &session, &records)?;
        let found = self
            .import_discover(
                ctx,
                ImportDiscoverParams {
                    agent: None,
                    period: ImportPeriod::Day,
                },
            )
            .await?;
        let selections = found
            .candidates
            .into_iter()
            .filter(|candidate| candidate.source.contains(&session))
            .map(|candidate| ImportSelection {
                source: candidate.source,
                revision: candidate.revision,
            })
            .collect();
        let imported = self
            .import_commit(
                ctx,
                ImportCommitParams {
                    agent: None,
                    selections,
                },
            )
            .await?;
        let agent = imported
            .outcomes
            .into_iter()
            .find_map(|outcome| outcome.agent.filter(|_| outcome.error.is_none()))
            .ok_or_else(|| RpcError::conflict("the saved conversation could not be imported"))?;
        std::fs::remove_file(&placed).map_err(RpcError::internal)?;
        let (worktree, _) = self
            .provision_branch(&agent, &project, branch, None)
            .await?;
        self.launcher
            .place_conversation(&worktree, &session, &records)?;
        let owner = crate::rail::agent_id(&agent)?;
        let folder = worktree.to_string_lossy().into_owned();
        self.shared
            .on_core(here!(), move |shared| {
                shared.rail().save_conversation(owner, &session, &folder)
            })
            .await?;
        Ok(agent)
    }
}
