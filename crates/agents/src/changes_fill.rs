use std::path::Path;

use crate::rail::{Rail, Written, agent_id};
use crate::worktree::{Git, Starts};

#[derive(serde::Deserialize, Default)]
#[serde(default)]
struct Earlier {
    edits: Vec<String>,
    starts: Starts,
}

pub(crate) fn fill_earlier(rail: &Rail, git: &Git, project: &Path) -> rusqlite::Result<()> {
    if !rail.claim_fill()? {
        return Ok(());
    }
    let mut filled = false;
    for (id, _) in rail.kept_facts().unwrap_or_default() {
        filled |= fill_agent(rail, git, project, id)?;
    }
    if filled {
        count_changes(rail, git);
    }
    Ok(())
}

pub(crate) fn fill_agent(
    rail: &Rail,
    git: &Git,
    project: &Path,
    id: crate::AgentId,
) -> rusqlite::Result<bool> {
    let Some(keeper) = rail.changes_keeper(id) else {
        return Ok(false);
    };
    let Some(earlier) = rail
        .kept_fact(id)?
        .and_then(|json| serde_json::from_str::<Earlier>(&json).ok())
    else {
        return Ok(false);
    };
    let branch = agent_id(&id.to_string())
        .ok()
        .and_then(|id| rail.node(id).ok())
        .and_then(|node| rail.worktree_of(&node).ok().flatten())
        .map(|worktree| worktree.branch);
    let mut filled = false;
    for file in &earlier.edits {
        let Some(change) = git.earlier_write(
            project,
            file,
            &earlier.starts,
            &keeper.agent,
            branch.as_deref(),
        ) else {
            continue;
        };
        let blob = |side: &Option<crate::worktree::Side>| side.as_ref().map(|s| s.blob.clone());
        let (before, after) = (blob(&change.before), blob(&change.after));
        git.add_changes(&change.repo, &keeper.workstream, &change.stored())
            .ok();
        rail.note_earlier(
            &keeper,
            &Written {
                repo: &change.repo.display().to_string(),
                checkout: &change.top.display().to_string(),
                path: &change.path,
                before: before.as_deref(),
                after: after.as_deref(),
                too_large: change.too_large(),
            },
        )?;
        filled = true;
    }
    Ok(filled)
}

pub(crate) fn count_changes(rail: &Rail, git: &Git) {
    let counted: Vec<_> = rail
        .uncounted()
        .unwrap_or_default()
        .into_iter()
        .map(|of| {
            let (added, removed) = git.line_counts(
                Path::new(&of.repo),
                of.before.as_deref(),
                of.after.as_deref(),
            );
            (of, added, removed)
        })
        .collect();
    let mut workstreams = std::collections::BTreeSet::new();
    for (of, added, removed) in &counted {
        if let Err(err) = rail.set_counts(of, *added, *removed) {
            log::warn!("agents: could not count changes to {}: {err}", of.path);
        }
        workstreams.insert(of.workstream.clone());
    }
    for workstream in workstreams {
        for (repo, blobs) in rail.kept_blobs(&workstream).unwrap_or_default() {
            let _ = git.keep_changes(Path::new(&repo), &workstream, &blobs);
        }
    }
}
