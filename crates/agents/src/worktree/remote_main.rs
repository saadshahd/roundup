use std::io::Read;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;
use wait_timeout::ChildExt;

use contracts::agent::{FetchedMain, RemoteMain};
use rpc::RpcError;

use super::Git;
use super::error::WorktreeError;
use super::remote::argv;

const READ_LIMIT: Duration = Duration::from_secs(5);
const FETCH_LIMIT: Duration = Duration::from_secs(60);

const NEVER_PROMPT: &str = r#"GIT_TERMINAL_PROMPT=0 GIT_SSH_COMMAND="${GIT_SSH_COMMAND:-$(git config --get core.sshCommand || echo ssh)} -o BatchMode=yes" exec git "$@""#;

struct Fetched {
    name: String,
    id: String,
}

fn unreachable(cause: impl Into<String>) -> RpcError {
    WorktreeError::RemoteUnreachable(cause.into()).into()
}

impl Git {
    fn fetched_main(&self, repo: &Path) -> Option<Fetched> {
        let full = self
            .run(
                repo,
                &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
            )
            .ok()?;
        let name = full.strip_prefix("origin/")?.to_owned();
        let id = self.commit_at(repo, &format!("refs/remotes/origin/{name}^{{commit}}"))?;
        Some(Fetched { name, id })
    }

    pub fn remote_main(&self, repo: &Path) -> Result<RemoteMain, RpcError> {
        let Some(local) = self.fetched_main(repo) else {
            return Ok(RemoteMain::None);
        };
        let reference = format!("refs/heads/{}", local.name);
        let out = self.network(repo, &["ls-remote", "origin", &reference], READ_LIMIT)?;
        let remote = out
            .lines()
            .find_map(|line| line.split_once('\t').filter(|(_, name)| *name == reference))
            .map(|(id, _)| id)
            .ok_or_else(|| unreachable(format!("the remote has no branch {}", local.name)))?;
        Ok(if remote == local.id {
            RemoteMain::Current
        } else {
            RemoteMain::Moved
        })
    }

    pub fn fetch_remote_main(&self, repo: &Path) -> Result<FetchedMain, RpcError> {
        let Some(before) = self.fetched_main(repo) else {
            return Err(unreachable("the repository has no remote main to fetch"));
        };
        self.fetch_tracking(
            repo,
            "origin",
            &[&format!("refs/heads/{}", before.name)],
            &[
                "--no-tags",
                "--no-write-fetch-head",
                "--no-recurse-submodules",
            ],
            Some(FETCH_LIMIT),
        )
        .map_err(|cause| {
            unreachable(cause.strip_prefix("remote_unreachable: ").unwrap_or(&cause))
        })?;
        let after = self
            .fetched_main(repo)
            .ok_or_else(|| unreachable("the fetch left no remote main"))?;
        let commits = self
            .run(
                repo,
                &["rev-list", "--count", &after.id, &format!("^{}", before.id)],
            )
            .map_err(unreachable)?
            .parse()
            .unwrap_or(0);
        Ok(FetchedMain { commits })
    }

    pub(super) fn network(
        &self,
        repo: &Path,
        args: &[&str],
        limit: Duration,
    ) -> Result<String, RpcError> {
        let limit = self.network_limit.unwrap_or(limit);
        let mut command = argv(["sh", "-c", NEVER_PROMPT, "sh"]);
        command.extend(args.iter().map(|arg| (*arg).to_owned()));
        let (status, stdout, stderr) = match self.remote().map_err(unreachable)? {
            Some(machine) => {
                let out = self
                    .exec_on(&machine, repo, &command, limit)
                    .map_err(unreachable)?;
                (out.status, out.stdout, out.stderr)
            }
            None => self.spawn_bounded(repo, &command, limit)?,
        };
        if status.success() {
            return Ok(String::from_utf8_lossy(&stdout).trim_end().to_owned());
        }
        let cause = String::from_utf8_lossy(&stderr).trim().to_owned();
        Err(unreachable(if cause.is_empty() {
            format!("git {} failed", args.join(" "))
        } else {
            cause
        }))
    }

    fn spawn_bounded(
        &self,
        repo: &Path,
        command: &[String],
        limit: Duration,
    ) -> Result<(std::process::ExitStatus, Vec<u8>, Vec<u8>), RpcError> {
        let io = |err: std::io::Error| unreachable(err.to_string());
        let mut stdout = tempfile::tempfile().map_err(io)?;
        let mut stderr = tempfile::tempfile().map_err(io)?;
        let Some((program, args)) = command.split_first() else {
            return Err(unreachable("no git command to run".to_owned()));
        };
        let mut child = rpc::busy::command(self.program(program))
            .args(args)
            .current_dir(repo)
            .env("PATH", &self.path)
            .stdin(Stdio::null())
            .stdout(stdout.try_clone().map_err(io)?)
            .stderr(stderr.try_clone().map_err(io)?)
            .process_group(0)
            .spawn()
            .map_err(|err| unreachable(super::git_spawn_error(err)))?;
        let waited = child.wait_timeout(limit).map_err(io);
        if let Some(pid) = i32::try_from(child.id())
            .ok()
            .and_then(rustix::process::Pid::from_raw)
        {
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
        let Some(status) = waited? else {
            let _ = child.wait();
            return Err(unreachable(format!(
                "the remote did not answer within {} ms",
                limit.as_millis()
            )));
        };
        let read = |file: &mut std::fs::File| {
            let mut bytes = Vec::new();
            std::io::Seek::rewind(file)
                .and_then(|()| file.read_to_end(&mut bytes))
                .map_err(io)?;
            Ok::<_, RpcError>(bytes)
        };
        Ok((status, read(&mut stdout)?, read(&mut stderr)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gp13423a_a_missing_git_names_git_on_every_path_command_fetch() {
        let empty = tempfile::tempdir().unwrap();
        let mut git = Git::from_env();
        git.path = empty.path().into();
        let repo = tempfile::tempdir().unwrap();
        let err = git
            .network(repo.path(), &["fetch"], Duration::from_secs(5))
            .unwrap_err();
        let text = format!("{err} {err:?}");
        assert!(text.contains("git") && text.contains("not found"), "{text}");
        assert_eq!(std::fs::read_dir(repo.path()).unwrap().count(), 0);
    }
}
