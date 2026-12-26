use std::path::Path;
use std::time::Duration;

use contracts::agent::{CompareTarget, FileComparison, OwnedGroup};
use rpc::RpcError;

use super::Git;
use super::{failed, invalid};

const FETCH_LIMIT: Duration = Duration::from_secs(60);

impl Git {
    pub fn ci_branch_group(
        &self,
        project: &Path,
        agent: &str,
        branch: &str,
    ) -> Result<OwnedGroup, RpcError> {
        let (reference, base, name) = self.fetch_ci_branch(project, agent, branch)?;
        Ok(OwnedGroup {
            repo: project.display().to_string(),
            checkout: project.display().to_string(),
            branch: branch.to_owned(),
            base: name,
            base_commit: base.clone(),
            files: self.files_against(project, &base, Some(&reference))?,
        })
    }

    pub fn compare_ci_file(
        &self,
        project: &Path,
        agent: &str,
        branch: &str,
        path: &str,
    ) -> Result<FileComparison, RpcError> {
        let (reference, base, _) = self.fetch_ci_branch(project, agent, branch)?;
        self.compare_file_at(
            project,
            path,
            CompareTarget::Branch,
            Some(&base),
            &reference,
        )
    }

    pub fn fetch_ci_continue(
        &self,
        project: &Path,
        branch: &str,
        conversation: &str,
    ) -> Result<(String, Vec<u8>), RpcError> {
        let saved = format!("refs/roundup/conversations/{conversation}");
        let kept = format!(
            "refs/roundup/changes/{}-conversation",
            conversation.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_")
        );
        for name in [format!("refs/heads/{branch}"), saved.clone()] {
            if name.contains("/-") || self.run(project, &["check-ref-format", &name]).is_err() {
                return Err(invalid("unsafe_branch", "not a branch name"));
            }
        }
        for refspec in [
            format!("refs/heads/{branch}:refs/heads/{branch}"),
            format!("+{saved}:{kept}"),
        ] {
            self.network(
                project,
                &[
                    "fetch",
                    "--no-tags",
                    "--no-write-fetch-head",
                    "origin",
                    &refspec,
                ],
                FETCH_LIMIT,
            )?;
        }
        let files = self
            .run(project, &["ls-tree", "--name-only", &kept])
            .map_err(failed)?;
        let session = files
            .lines()
            .find_map(|file| file.strip_suffix(".jsonl"))
            .ok_or_else(|| failed("the run saved no conversation"))?;
        let shown = self
            .output(project, &["show", &format!("{kept}:{session}.jsonl")], None)
            .map_err(failed)?;
        if !shown.status.success() {
            return Err(failed("the saved conversation could not be read"));
        }
        Ok((session.to_owned(), shown.stdout))
    }

    fn fetch_ci_branch(
        &self,
        project: &Path,
        agent: &str,
        branch: &str,
    ) -> Result<(String, String, String), RpcError> {
        let reference = format!(
            "refs/roundup/changes/{}",
            agent.replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_")
        );
        if branch.starts_with('-')
            || self
                .run(
                    project,
                    &["check-ref-format", &format!("refs/heads/{branch}")],
                )
                .is_err()
        {
            return Err(invalid("unsafe_branch", "not a branch name"));
        }
        self.network(
            project,
            &[
                "-c",
                "gc.auto=0",
                "-c",
                "maintenance.auto=false",
                "fetch",
                "--no-tags",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
                "origin",
                &format!("+refs/heads/{branch}:{reference}"),
            ],
            FETCH_LIMIT,
        )?;
        let (name, default) = self
            .default_branch(project)
            .ok_or_else(|| failed("no default branch"))?;
        let base = self
            .run(project, &["merge-base", &default, &reference])
            .map_err(failed)?;
        Ok((reference, base, name))
    }
}
