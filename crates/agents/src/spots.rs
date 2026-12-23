use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

use super::*;
use crate::worktree::PlacedSpot;
use contracts::agent::{CompareTarget, OwnedGroupKey, PostSpotsParams, Spots};

#[derive(Default)]
pub(crate) struct Posted(Mutex<HashMap<String, BTreeMap<String, Vec<PlacedSpot>>>>);

impl Posted {
    fn replace(&self, id: &str, source: String, spots: Vec<PlacedSpot>) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let sources = all.entry(id.to_owned()).or_default();
        if spots.is_empty() {
            sources.remove(&source);
        } else {
            sources.insert(source, spots);
        }
    }

    fn of(&self, id: &str) -> Vec<(String, PlacedSpot)> {
        let all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        all.get(id)
            .into_iter()
            .flatten()
            .flat_map(|(source, spots)| spots.iter().map(|spot| (source.clone(), spot.clone())))
            .collect()
    }
}

impl Agents {
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn post_spots(&self, p: PostSpotsParams) -> Result<(), RpcError> {
        let source = p.source.trim().to_owned();
        if source.is_empty() || source.chars().count() > 40 {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "bad_source: a source holds 1 to 40 characters",
            ));
        }
        let edits = self.recorded_edits(&p.id)?;
        let record = self.shared.worktree_of(&p.id)?;
        let (git, _) = self.shared.git.bounded().at(
            record.as_ref().and_then(|r| r.location.as_ref()),
            self.project_dir(),
        );
        let worktree = record.map(|record| record.path);
        let folder = worktree
            .clone()
            .or_else(|| match self.shared.runs().slot(&p.id) {
                Some(Slot::Running(run)) => Some(PathBuf::from(run.cwd())),
                _ => None,
            });
        let Some(folder) = folder else {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("no_folder: {} has no folder to read paths from", p.id),
            ));
        };
        let placed = tokio::task::spawn_blocking(move || {
            let roots = match worktree {
                Some(path) => std::fs::canonicalize(path).into_iter().collect(),
                None => git.written_tops(&edits),
            };
            git.place_spots(&roots, &folder, &p.spots)
        })
        .await
        .map_err(|err| RpcError::from(worktree::WorktreeError::Failed(err.to_string())))??;
        self.shared.posted.replace(&p.id, source, placed);
        Ok(())
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn spots(
        &self,
        id: &str,
        group: Option<OwnedGroupKey>,
    ) -> Result<Spots, RpcError> {
        let posted = self.shared.posted.of(id);
        let worktree = self.diff_worktree(id, group, CompareTarget::Tree).await?;
        let (git, _) = self
            .shared
            .git
            .bounded()
            .at(worktree.location.as_ref(), self.project_dir());
        let top = worktree.path;
        let spots = tokio::task::spawn_blocking(move || {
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
