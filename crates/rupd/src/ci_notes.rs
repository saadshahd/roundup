use std::collections::BTreeSet;
use std::future::Future;
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use rpc::RpcError;

use crate::ci::ref_safe;
use crate::github_channel::git;
use crate::github_send::commit_tree;

const NOTES: &str = "refs/roundup/notes";
const FILE: &str = "note.txt";

fn next_number() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = u64::try_from(provenance::now_ms()).unwrap_or(0);
    LAST.fetch_max(now, Ordering::SeqCst);
    LAST.fetch_add(1, Ordering::SeqCst) + 1
}

pub async fn push(dir: &Path, run_key: &str, body: &str) -> Result<(), RpcError> {
    if !ref_safe(run_key) {
        return Err(RpcError::internal("the run key is not a ref-safe name"));
    }
    let blob = git(dir, &["hash-object", "-w", "--stdin"], Some(body)).await?;
    let tree = git(
        dir,
        &["mktree"],
        Some(&format!("100644 blob {}\t{FILE}\n", blob.trim())),
    )
    .await?;
    let commit = commit_tree(dir, tree.trim()).await?;
    git(
        dir,
        &[
            "push",
            "--quiet",
            "origin",
            &format!("{commit}:{NOTES}/{run_key}/{}", next_number()),
        ],
        None,
    )
    .await
    .map(drop)
}

fn git_out(dir: &Path, args: &[&str]) -> io::Result<String> {
    let done = rpc::busy::output(rpc::busy::command("git").args(args).current_dir(dir))?;
    if !done.status.success() {
        return Err(io::Error::other("git could not read the run's notes"));
    }
    Ok(String::from_utf8_lossy(&done.stdout).into_owned())
}

fn fresh(
    dir: &Path,
    run_key: &str,
    delivered: &BTreeSet<String>,
) -> io::Result<Vec<(String, String)>> {
    let listed = git_out(
        dir,
        &["ls-remote", "origin", &format!("{NOTES}/{run_key}/*")],
    )?;
    let mut refs: Vec<(u64, &str)> = listed
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, name)| name))
        .filter(|name| !delivered.contains(*name))
        .filter_map(|name| Some((name.rsplit('/').next()?.parse().ok()?, name)))
        .collect();
    refs.sort_unstable();
    let mut notes = Vec::new();
    for (_, name) in refs {
        git_out(dir, &["fetch", "--no-tags", "--quiet", "origin", name])?;
        let text = git_out(dir, &["show", &format!("FETCH_HEAD:{FILE}")])?;
        notes.push((name.to_owned(), text));
    }
    Ok(notes)
}

pub async fn deliver<F, Fut>(
    dir: &Path,
    run_key: &str,
    delivered: &mut BTreeSet<String>,
    mut give: F,
) -> io::Result<usize>
where
    F: FnMut(String) -> Fut,
    Fut: Future<Output = io::Result<()>>,
{
    if !ref_safe(run_key) {
        return Err(io::Error::other("the run key is not a ref-safe name"));
    }
    let mut count = 0;
    for (name, note) in fresh(dir, run_key, delivered)? {
        give(note).await?;
        delivered.insert(name);
        count += 1;
    }
    Ok(count)
}

impl crate::Daemon {
    pub(crate) async fn ci_note_run(
        &self,
        params: &serde_json::Value,
    ) -> Result<Option<String>, RpcError> {
        let Some(to) = params.get("to").and_then(serde_json::Value::as_str) else {
            return Ok(None);
        };
        let Some(link) = self.agents.ci_link_of(to).await? else {
            return Ok(None);
        };
        if !self.extensions.takes_notes(self) {
            return Err(RpcError::new(
                rpc::code::CONFLICT,
                "a CI Agent takes no notes: the Project's switch for them is off",
            ));
        }
        Ok(link.agent.split('/').next().map(str::to_owned))
    }
}
