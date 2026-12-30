use std::path::{Path, PathBuf};

use contracts::agent::{AdoptParams, Adoptable, RailNode};
use rpc::RpcError;

use super::*;
use crate::core::here;

impl Agents {
    async fn adoption_claims(&self) -> Result<(Vec<PathBuf>, Vec<PathBuf>), RpcError> {
        let mut recorded: Vec<PathBuf> = Vec::new();
        let mut taken: Vec<PathBuf> = Vec::new();
        let nodes = self
            .shared
            .on_core(here!(), |shared| shared.rail().tree())
            .await?;
        for node in nodes {
            let Some(worktree) = node.worktree() else {
                continue;
            };
            let path = PathBuf::from(worktree.path);
            recorded.push(path.clone());
            taken.push(path);
        }
        let mut busy = taken;
        busy.extend(
            self.shared
                .terminals
                .list()
                .await
                .into_iter()
                .filter(|info| info.running)
                .map(|info| PathBuf::from(info.cwd)),
        );
        Ok((busy, recorded))
    }

    pub async fn adoptable(&self, ctx: &Ctx) -> Result<Vec<Adoptable>, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not list worktrees to adopt",
            ));
        }
        let (busy, recorded) = self.adoption_claims().await?;
        let (git, project) = (self.shared.git.bounded(), self.project_dir().to_owned());
        crate::lane::unlaned()
            .joined(move || git.adoptable(&project, &busy, &recorded))
            .await
            .map_err(RpcError::internal)?
    }

    pub async fn adopt(&self, ctx: &Ctx, params: AdoptParams) -> Result<RailNode, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not adopt a worktree"));
        }
        let AdoptParams {
            path,
            branch,
            launch,
        } = params;
        let (busy, recorded) = self.adoption_claims().await?;
        let (git, project) = (self.shared.git.bounded(), self.project_dir().to_owned());
        let checked = crate::lane::unlaned()
            .joined({
                let path = PathBuf::from(&path);
                move || git.adopt_check(&project, &path, &branch, &busy, &recorded)
            })
            .await
            .map_err(RpcError::internal)??;
        let spawn: contracts::agent::SpawnParams = serde_json::from_value(serde_json::json!({
            "cwd": checked.path.to_string_lossy(),
            "prompt": null,
        }))
        .map(
            |spawn: contracts::agent::SpawnParams| contracts::agent::SpawnParams {
                launch,
                ..spawn
            },
        )
        .map_err(RpcError::internal)?;
        let request = self.spawn_request(ctx, spawn).await?;
        self.note_start(&request)?;
        let (request, inserted) = self
            .shared
            .on_core(here!(), move |shared| {
                let inserted = Self::insert_spawned(shared, &mut shared.rail(), &request);
                (request, inserted)
            })
            .await;
        let (id, attempt) = inserted?;
        let request = Box::pin(self.write_files(&id, &attempt, request)).await?;
        let record = contracts::agent::Worktree {
            path: checked.path.to_string_lossy().into_owned(),
            branch: checked.branch.clone(),
            base: checked.base.clone(),
            adopted: true,
        };
        let agent = crate::rail::agent_id(&id)?;
        let (stored, location) = (record.clone(), checked.location.clone());
        let recorded = self
            .shared
            .on_core(here!(), move |shared| {
                shared
                    .rail()
                    .set_worktree(agent, &stored, location.as_ref())
            })
            .await;
        ctx.emit(EventData::RailChanged);
        let started = match recorded {
            Ok(()) => self
                .run_agent(
                    Launch {
                        id: &id,
                        attempt: &attempt,
                        cwd: Path::new(&record.path),
                        origin: Origin::Fresh,
                        attach: Attach::Now,
                        permission: request.permission,
                        size: request.size,
                        branch: None,
                        base: None,
                        prompt: None,
                    },
                    None,
                    true,
                )
                .await
                .map(drop),
            Err(err) => Err(RpcError::from(err)),
        };
        if let Err(err) = started {
            let agent = crate::rail::agent_id(&id)?;
            let forgotten = id.clone();
            let removed = self
                .shared
                .on_core(here!(), move |shared| {
                    let mut rail = shared.rail();
                    let mut runs = shared.runs();
                    runs.forget(&forgotten);
                    shared.events.observed.notify_waiters();
                    rail.remove(agent)
                })
                .await;
            report_undo("remove the adopting Agent from the Rail", removed);
            ctx.emit(EventData::RailChanged);
            return Err(err);
        }
        ctx.emit(EventData::RailChanged);
        self.shared.node_on_core(&id).await
    }
}
