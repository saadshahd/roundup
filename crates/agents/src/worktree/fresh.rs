//! G2c, G2d: where a new branch starts, read from refs a background refresh fetched into `refs/remotes/` alone, so the Project's
//! `HEAD`, branch, index and files stay as they were.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rpc::RpcError;

use super::{Git, Provision, failed, invalid};

const FETCH_BUDGET: Duration = Duration::from_secs(5);

impl Git {
    /// The commit a new branch starts at, read from the refs the last `refresh` fetched and never
    /// from the network: `existing`, the branch's own tip, else `branch`'s tip on `origin`, else the
    /// Base's upstream tip when `head` is behind it, else `head`.
    pub(super) fn start_commit(
        &self,
        project: &Path,
        base: &str,
        branch: Option<&str>,
        existing: Option<String>,
        head: String,
    ) -> String {
        existing
            .or_else(|| self.last_fetched_tip(project, base, branch, &head))
            .unwrap_or(head)
    }

    pub(super) fn cut_point(
        &self,
        project: &Path,
        from: Option<&str>,
    ) -> Result<Option<(String, String)>, RpcError> {
        if let Some(from) = from {
            return self
                .read(project, from)
                .map(|commit| Some((commit, from.to_owned())))
                .ok_or_else(|| invalid("unknown_base", from));
        }
        Ok(self.default_branch(project).and_then(|(name, reference)| {
            self.read(project, &reference).map(|commit| (commit, name))
        }))
    }

    pub(super) fn base_head(&self, project: &Path) -> Result<(String, String), RpcError> {
        let commit = self.run(project, &["rev-parse", "HEAD"]).map_err(|err| {
            if self.check_deadline().is_err() {
                failed(err)
            } else {
                invalid("not_a_git_project", project.display())
            }
        })?;
        let base = self
            .run(project, &["symbolic-ref", "--short", "HEAD"])
            .map_err(|err| {
                if self.check_deadline().is_err() {
                    failed(err)
                } else {
                    invalid("no_base", "HEAD is detached")
                }
            })?;
        Ok((commit, base))
    }

    /// G2d: fetch the Project's remotes into `refs/remotes/`, within 5 s in all. The Project's
    /// `HEAD`, branch, index and files stay as they were.
    pub fn refresh(&self, project: &Path) -> Result<(), String> {
        let end = Instant::now() + FETCH_BUDGET;
        let mut remotes = Vec::new();
        if self.has_remote(project, "origin") {
            remotes.push("origin".to_owned());
        }
        if let Ok(base) = self.run(project, &["symbolic-ref", "--short", "HEAD"])
            && let Some((remote, _, _)) = self.upstream_of(project, &base)
            && !remotes.contains(&remote)
        {
            remotes.push(remote);
        }
        for remote in remotes {
            self.fetch_within(
                project,
                &[
                    "fetch",
                    "--no-tags",
                    "--no-write-fetch-head",
                    &remote,
                    &format!("+refs/heads/*:refs/remotes/{remote}/*"),
                ],
                end,
            )?;
        }
        Ok(())
    }

    fn last_fetched_tip(
        &self,
        project: &Path,
        base: &str,
        branch: Option<&str>,
        head: &str,
    ) -> Option<String> {
        if let Some(tip) =
            branch.and_then(|b| self.read(project, &format!("refs/remotes/origin/{b}")))
        {
            return Some(tip);
        }
        let (_, _, tracking) = self.upstream_of(project, base)?;
        self.behind_tip(project, &tracking, head)
    }

    fn behind_tip(&self, project: &Path, tracking: &str, head: &str) -> Option<String> {
        let tip = self.read(project, tracking)?;
        let behind = self
            .output(project, &["merge-base", "--is-ancestor", head, &tip], None)
            .is_ok_and(|out| out.status.success());
        (behind && tip != head).then_some(tip)
    }

    pub(super) fn read(&self, project: &Path, name: &str) -> Option<String> {
        self.run(
            project,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{name}^{{commit}}"),
            ],
        )
        .ok()
    }

    fn has_remote(&self, project: &Path, remote: &str) -> bool {
        self.run(
            project,
            &["config", "--get", &format!("remote.{remote}.url")],
        )
        .is_ok()
    }

    /// The remote, the branch ref on it and the local ref that tracks it, for `base`.
    fn upstream_of(&self, project: &Path, base: &str) -> Option<(String, String, String)> {
        let remote = self
            .run(
                project,
                &["config", "--get", &format!("branch.{base}.remote")],
            )
            .ok()?;
        let merge = self
            .run(
                project,
                &["config", "--get", &format!("branch.{base}.merge")],
            )
            .ok()?;
        if remote == "." {
            return None;
        }
        let tracking = self
            .run(
                project,
                &[
                    "rev-parse",
                    "--symbolic-full-name",
                    &format!("{base}@{{upstream}}"),
                ],
            )
            .ok()?;
        Some((remote, merge, tracking))
    }

    fn fetch_within(&self, project: &Path, args: &[&str], end: Instant) -> Result<String, String> {
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("the 5 s budget is spent".to_owned());
        }
        self.network(project, args, left).map_err(|err| err.message)
    }
}

/// G2d: one stage of a spawn, with the Agent's id and the milliseconds it took.
pub(crate) fn spawn_trace(id: &str, stage: &str, since: Instant) {
    log::info!(
        "agents: spawn_trace id={id} stage={stage} ms={}",
        since.elapsed().as_millis()
    );
}

pub(crate) fn spawn_stage<T>(
    id: &str,
    stage: &str,
    since: Instant,
    result: Result<T, rpc::RpcError>,
) -> Result<T, rpc::RpcError> {
    let Err(mut err) = result else {
        spawn_trace(id, stage, since);
        return result;
    };
    let ms = since.elapsed().as_millis();
    log::info!("agents: spawn_trace id={id} stage={stage} ms={ms} failed=true");
    if err.message.ends_with("Git deadline exceeded") {
        err.message = format!("{} in {stage} after {ms} ms", err.message);
    }
    Err(err)
}

/// `cwd` mapped into `worktree_path`, the same subpath it was of `project`; `None` when `cwd` is
/// not under `project` at all (left for the usual cwd validation to reject).
pub fn map_cwd(project: &Path, cwd: &Path, worktree_path: &Path) -> Option<PathBuf> {
    let relative = cwd.strip_prefix(project).ok()?;
    Some(worktree_path.join(relative))
}

impl Provision {
    /// The Agent id its ownership ref `refs/roundup/provisioning/<id>/…` names.
    pub(crate) fn agent_id(&self) -> &str {
        self.owner.split('/').nth(3).unwrap_or_default()
    }
}
