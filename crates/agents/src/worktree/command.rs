//! Git command serialization, bounded output and process-group cleanup.

use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

use super::Git;

/// The longest a write waits for its turn behind other writes.
const QUEUE: Duration = Duration::from_secs(120);

/// G2a: the longest a command that keeps changing its folder runs, under the App's 30 s call bound.
const CHANGING_CAP: Duration = Duration::from_secs(25);

/// How often a command's folder is measured for change.
const PROBE: Duration = Duration::from_millis(250);

impl Git {
    /// IA8643a: only a command that takes the repository's locks runs in turn; a read never waits.
    fn is_read(args: &[&str]) -> bool {
        let args = args.strip_prefix(&["--no-optional-locks"]).unwrap_or(args);
        match args {
            ["worktree", sub, ..] => *sub == "list",
            ["config", flag, ..] => flag.starts_with("--get"),
            [
                "status" | "rev-list" | "rev-parse" | "for-each-ref" | "diff" | "log" | "show"
                | "merge-base" | "cat-file" | "ls-files" | "ls-tree" | "symbolic-ref" | "diff-tree"
                | "name-rev" | "describe" | "show-ref" | "grep",
                ..,
            ] => true,
            _ => false,
        }
    }

    /// IA8643b: a write's wait in the queue is not part of the bound its command has.
    fn hold(&self, queue: Option<Instant>) -> Result<Guard<'_>, String> {
        let (lock, released) = &*self.lock;
        let busy = lock.lock().unwrap_or_else(|err| {
            lock.clear_poison();
            err.into_inner()
        });
        let mut busy = match queue {
            Some(deadline) => {
                let (busy, _) = released
                    .wait_timeout_while(
                        busy,
                        deadline.saturating_duration_since(Instant::now()),
                        |busy| *busy,
                    )
                    .unwrap_or_else(|err| err.into_inner());
                if *busy {
                    return Err("Git deadline exceeded".into());
                }
                busy
            }
            None => released
                .wait_while(busy, |busy| *busy)
                .unwrap_or_else(|err| err.into_inner()),
        };
        *busy = true;
        Ok(Guard(self))
    }

    pub(super) fn check_deadline(&self) -> Result<(), String> {
        if self.deadline.is_some_and(|end| Instant::now() >= end) {
            Err("Git deadline exceeded".into())
        } else {
            Ok(())
        }
    }

    pub(super) fn output(
        &self,
        project: &Path,
        args: &[&str],
        input: Option<&str>,
    ) -> Result<Output, String> {
        self.output_watching(project, args, input, None)
    }

    /// G2a: `run`, whose bound restarts each time `folder`'s size changes, up to `CHANGING_CAP`:
    /// a checkout that is still writing goes on, and one that stalls still ends.
    pub(super) fn run_while_changing(
        &self,
        project: &Path,
        args: &[&str],
        folder: &Path,
    ) -> Result<String, String> {
        let output = self.output_watching(project, args, None, Some(folder))?;
        if !output.status.success() {
            return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    fn output_watching(
        &self,
        project: &Path,
        args: &[&str],
        input: Option<&str>,
        folder: Option<&Path>,
    ) -> Result<Output, String> {
        let read = Self::is_read(args);
        // A write's turn may wait up to `QUEUE`, however short the operation's bound is.
        let _hold = if read {
            self.check_deadline()?;
            None
        } else {
            Some(self.hold(self.deadline.map(|end| end.max(Instant::now() + QUEUE)))?)
        };
        let deadline = self.deadline.map(|end| {
            if read {
                end
            } else if let (Some(step_end), Some(_)) = (self.step_end, folder) {
                (Instant::now() + self.bound).min(step_end)
            } else {
                end.max(Instant::now() + self.bound)
            }
        });
        let check_deadline = |end: Instant| {
            if Instant::now() >= end {
                Err("Git deadline exceeded".to_owned())
            } else {
                Ok(())
            }
        };
        if let Some(machine) = self.remote()? {
            return self.output_remote(&machine, project, args, input);
        }
        let stdin = match input {
            Some(input) => {
                let mut file = tempfile::tempfile().map_err(|err| err.to_string())?;
                file.write_all(input.as_bytes())
                    .map_err(|err| err.to_string())?;
                std::io::Seek::rewind(&mut file).map_err(|err| err.to_string())?;
                Stdio::from(file)
            }
            None => Stdio::null(),
        };
        let mut command = rpc::busy::command("git");
        command
            .current_dir(project)
            .env("PATH", &self.path)
            .args(args)
            .stdin(stdin);
        // Landing retains its configured check and Git/hook lifetime, including rollback.
        let Some(mut deadline) = deadline else {
            return rpc::busy::output_with_stdin(&mut command).map_err(|err| err.to_string());
        };
        rpc::busy::counted(&mut command, |command| {
            let cap = self.step_end.map_or(Instant::now() + CHANGING_CAP, |end| {
                end.min(Instant::now() + CHANGING_CAP)
            });
            let mut watch = folder.map(|folder| (folder, size_of(folder), Instant::now()));
            // Files avoid pipe backpressure and inherited hook pipes keeping collection alive.
            let mut stdout = tempfile::tempfile().map_err(|err| err.to_string())?;
            let mut stderr = tempfile::tempfile().map_err(|err| err.to_string())?;
            command
                .stdout(stdout.try_clone().map_err(|err| err.to_string())?)
                .stderr(stderr.try_clone().map_err(|err| err.to_string())?)
                .process_group(0);
            check_deadline(deadline)?;
            let mut child = command.spawn().map_err(|err| err.to_string())?;
            let status = loop {
                // Retain output-limit checks without waiting past the operation's shared budget.
                let pause = Duration::from_millis(5)
                    .min(deadline.saturating_duration_since(Instant::now()));
                match child.wait_timeout(pause) {
                    Ok(Some(status)) => break Ok(status),
                    Ok(None) => {}
                    Err(err) => break Err(err.to_string()),
                }
                if let Err(err) = check_output_size(&stdout, &stderr) {
                    break Err(err);
                }
                if let Some((folder, size, probed)) = &mut watch
                    && probed.elapsed() >= PROBE
                {
                    *probed = Instant::now();
                    let now = size_of(folder);
                    if now != *size {
                        *size = now;
                        deadline = deadline.max((Instant::now() + self.bound).min(cap));
                    }
                }
                if let Err(err) = check_deadline(deadline) {
                    break Err(err);
                }
            };
            // A hook can spawn descendants even when Git has exited. End the entire owned group.
            if let Some(pid) = i32::try_from(child.id())
                .ok()
                .and_then(rustix::process::Pid::from_raw)
            {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
            if status.is_err() {
                let _ = child.wait();
            }
            let status = status?;
            check_output_size(&stdout, &stderr)?;
            std::io::Seek::rewind(&mut stdout).map_err(|err| err.to_string())?;
            std::io::Seek::rewind(&mut stderr).map_err(|err| err.to_string())?;
            let mut output = Output {
                status,
                stdout: Vec::new(),
                stderr: Vec::new(),
            };
            stdout
                .read_to_end(&mut output.stdout)
                .map_err(|err| err.to_string())?;
            stderr
                .read_to_end(&mut output.stderr)
                .map_err(|err| err.to_string())?;
            Ok(output)
        })
    }
}

/// The bytes under `folder`, its directories' entries included; `None` while it cannot be read.
fn size_of(folder: &Path) -> Option<u64> {
    fs_more::directory::directory_size_in_bytes(folder).ok()
}

fn check_output_size(stdout: &std::fs::File, stderr: &std::fs::File) -> Result<(), String> {
    if stdout.metadata().map_err(|err| err.to_string())?.len() > 16 * 1024 * 1024
        || stderr.metadata().map_err(|err| err.to_string())?.len() > 1024 * 1024
    {
        Err("Git output exceeds comparison budget".into())
    } else {
        Ok(())
    }
}

// Keep IO outside the state mutex so bounded contenders can reach their own timeout.
struct Guard<'a>(&'a Git);

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        let (lock, released) = &*self.0.lock;
        *lock.lock().unwrap_or_else(|err| {
            lock.clear_poison();
            err.into_inner()
        }) = false;
        // A waiter waking after its deadline must not strand the other contenders.
        released.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pm1a_git_grep_runs_as_a_read() {
        assert!(Git::is_read(&["grep", "-c", "-e", ""]));
        assert!(Git::is_read(&["--no-optional-locks", "grep", "-c"]));
    }

    #[test]
    fn cs8908a_update_ref_stdin_without_a_deadline_creates_the_ref() {
        let dir = tempfile::tempdir().unwrap();
        let git = Git::from_env();
        let run = |args: &[&str], input: Option<&str>| {
            let out = git.output(dir.path(), args, input).unwrap();
            assert!(out.status.success(), "{args:?}: {out:?}");
            String::from_utf8_lossy(&out.stdout).trim().to_owned()
        };
        run(&["init", "-q"], None);
        run(
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "x",
            ],
            None,
        );
        let head = run(&["rev-parse", "HEAD"], None);
        run(
            &["update-ref", "--stdin"],
            Some(&format!("create refs/agents/x {head}\n")),
        );
        assert_eq!(run(&["rev-parse", "refs/agents/x"], None), head);
    }
}
