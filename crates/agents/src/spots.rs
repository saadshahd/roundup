use std::path::PathBuf;

use super::*;
use crate::core::here;
use contracts::agent::{CompareTarget, OwnedGroupKey, PostSpotsParams, Spots};

impl Agents {
    pub(super) async fn post_spots(&self, p: PostSpotsParams) -> Result<(), RpcError> {
        let source = p.source.trim().to_owned();
        if source.is_empty() || source.chars().count() > 40 {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "bad_source: a source holds 1 to 40 characters",
            ));
        }
        let edits = self.recorded_edits(&p.id).await?;
        let record = self.shared.worktree_on_core(&p.id).await?;
        let (git, _) = self.shared.git.bounded().at(
            record.as_ref().and_then(|r| r.location.as_ref()),
            self.project_dir(),
        );
        let worktree = record.map(|record| record.path);
        let folder = match worktree.clone() {
            Some(path) => Some(path),
            None => {
                let key = p.id.clone();
                self.shared
                    .on_state(here!(), move |state| match state.runs().slot(&key) {
                        Some(Slot::Running(run)) => Some(PathBuf::from(run.cwd())),
                        _ => None,
                    })
                    .await
            }
        };
        let Some(folder) = folder else {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("no_folder: {} has no folder to read paths from", p.id),
            ));
        };
        let placed = crate::lane::unlaned()
            .joined(move || {
                let roots = match worktree {
                    Some(path) => std::fs::canonicalize(path).into_iter().collect(),
                    None => git.written_tops(&edits),
                };
                git.place_spots(&roots, &folder, &p.spots)
            })
            .await
            .map_err(|err| RpcError::from(worktree::WorktreeError::Failed(err.to_string())))??;
        let id = p.id;
        self.shared
            .on_state(here!(), move |state| {
                if let Some(facts) = state.runs().facts_mut(&id) {
                    facts.post(source, placed);
                }
                state.keep_facts(&id);
            })
            .await;
        Ok(())
    }

    pub(super) async fn spots(
        &self,
        id: &str,
        group: Option<OwnedGroupKey>,
    ) -> Result<Spots, RpcError> {
        let key = id.to_owned();
        let posted = self
            .shared
            .on_state(here!(), move |state| {
                state
                    .runs()
                    .agent(&key)
                    .map(|agent| agent.facts.posted())
                    .unwrap_or_default()
            })
            .await;
        let worktree = self.diff_worktree(id, group, CompareTarget::Tree).await?;
        let (git, _) = self
            .shared
            .git
            .bounded()
            .at(worktree.location.as_ref(), self.project_dir());
        let top = worktree.path;
        let spots = crate::lane::unlaned()
            .joined(move || {
                let top = std::fs::canonicalize(top).map_err(|err| err.to_string())?;
                Ok::<_, String>(git.read_spots(
                    &top,
                    posted.iter().map(|(source, spot)| (source.as_str(), spot)),
                ))
            })
            .await
            .map_err(|err| RpcError::from(worktree::WorktreeError::Failed(err.to_string())))?
            .map_err(|err| RpcError::from(worktree::WorktreeError::Failed(err)))?;
        Ok(Spots { spots })
    }
}

impl crate::core::State<'_> {
    pub(crate) fn keep_facts(&self, id: &str) {
        if !self.runs().agent(id).is_some_and(|a| a.facts.unsaved()) {
            return;
        }
        let Ok(node) = crate::rail::agent_id(id) else {
            return;
        };
        let mut rail = self.rail();
        let Some(facts) = self
            .runs()
            .agent_mut(id)
            .and_then(|a| a.facts.take_unsaved())
        else {
            return;
        };
        let kept = facts
            .map_err(|err| err.to_string())
            .and_then(|facts| rail.keep_facts(node, &facts).map_err(|err| err.to_string()));
        if let Err(err) = kept {
            log::warn!("agents: {id}: facts not kept: {err}");
        }
    }
}
