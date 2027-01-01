use std::io::{Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Output, Stdio};
use std::time::{Duration, Instant};
use wait_timeout::ChildExt;

use super::Git;

const QUEUE: Duration = Duration::from_secs(120);

const CHANGING_CAP: Duration = Duration::from_secs(25);

const PROBE: Duration = Duration::from_millis(250);

pub(crate) fn resolve(
    program: impl AsRef<std::ffi::OsStr>,
    path: &std::ffi::OsStr,
) -> std::path::PathBuf {
    let program = program.as_ref();
    let found = std::env::current_dir()
        .ok()
        .and_then(|cwd| which::which_in(program, Some(path), cwd).ok());
    found.unwrap_or_else(|| program.into())
}

impl Git {
    pub(super) fn program(&self, name: &str) -> std::path::PathBuf {
        resolve(name, &self.path)
    }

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
        let mut command = rpc::busy::command(self.program("git"));
        command
            .current_dir(project)
            .env("PATH", &self.path)
            .args(args)
            .stdin(stdin);
        let Some(mut deadline) = deadline else {
            return rpc::busy::output_with_stdin(&mut command)
                .map_err(|err| super::git_spawn_error_in(err, project));
        };
        rpc::busy::counted(&mut command, |command| {
            let cap = self.step_end.map_or(Instant::now() + CHANGING_CAP, |end| {
                end.min(Instant::now() + CHANGING_CAP)
            });
            let mut watch = folder.map(|folder| (folder, size_of(folder), Instant::now()));
            let mut stdout = tempfile::tempfile().map_err(|err| err.to_string())?;
            let mut stderr = tempfile::tempfile().map_err(|err| err.to_string())?;
            command
                .stdout(stdout.try_clone().map_err(|err| err.to_string())?)
                .stderr(stderr.try_clone().map_err(|err| err.to_string())?)
                .process_group(0);
            check_deadline(deadline)?;
            let mut child = command
                .spawn()
                .map_err(|err| super::git_spawn_error_in(err, project))?;
            let status = loop {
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

struct Guard<'a>(&'a Git);

impl Drop for Guard<'_> {
    fn drop(&mut self) {
        let (lock, released) = &*self.0.lock;
        *lock.lock().unwrap_or_else(|err| {
            lock.clear_poison();
            err.into_inner()
        }) = false;
        released.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn g21_a_missing_directory_is_not_git_not_found() {
        let parent = tempfile::tempdir().unwrap();
        let gone = parent.path().join("gone");
        let git = Git::with_path(std::env::var("PATH").unwrap());
        let err = git.output(&gone, &["status"], None).unwrap_err();
        assert!(err.contains(&gone.display().to_string()), "{err}");
        assert!(!err.contains("git not found"), "{err}");
        let err = git
            .output_watching(&gone, &["status"], None, Some(parent.path()))
            .unwrap_err();
        assert!(err.contains(&gone.display().to_string()), "{err}");
        assert!(!err.contains("git not found"), "{err}");
    }

    #[test]
    fn g21_a_missing_git_is_still_git_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let empty = tempfile::tempdir().unwrap();
        let git = Git::with_path(empty.path());
        let err = git.output(dir.path(), &["status"], None).unwrap_err();
        assert_eq!(err, "git not found");
        let err = git
            .output_watching(dir.path(), &["status"], None, Some(dir.path()))
            .unwrap_err();
        assert_eq!(err, "git not found");
    }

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

    #[test]
    fn gp13407a_a_missing_git_names_git() {
        let empty = tempfile::tempdir().unwrap();
        let mut git = Git::from_env();
        git.path = empty.path().into();
        let project = tempfile::tempdir().unwrap();
        for args in [&["worktree", "list"][..], &["worktree", "add", "x"][..]] {
            let err = git.output(project.path(), args, None).unwrap_err();
            assert!(err.contains("git") && err.contains("not found"), "{err}");
        }
        assert_eq!(std::fs::read_dir(project.path()).unwrap().count(), 0);
    }
}

#[cfg(test)]
mod gp13396 {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(dir: &Path, name: &str) -> std::path::PathBuf {
        let file = dir.join(name);
        std::fs::write(&file, "#!/bin/sh\necho \"$0\"\n").unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).unwrap();
        file
    }

    #[test]
    fn gp13396a_a_git_command_names_its_program_by_full_path() {
        let dir = tempfile::tempdir().unwrap();
        let fake = script(dir.path(), "git");
        let git = Git::with_path(dir.path());
        let program = git.program("git");
        assert!(program.is_absolute());
        assert_eq!(program, fake);
    }

    #[test]
    fn gp13396b_no_agents_command_sets_path_and_names_a_bare_program() {
        fn walk(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    found.push(path);
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        walk(&root, &mut files);
        let mut bare = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let source = text.split("#[cfg(test)]").next().unwrap();
            for (at, _) in source.match_indices(".env(\"PATH\"") {
                let before = &source[..at];
                let named = before.rfind("busy::command(").is_some_and(|start| {
                    let built = &before[start..];
                    built.contains("self.program(") || built.contains("resolve(")
                });
                if !named {
                    let line = before.matches('\n').count() + 1;
                    bare.push(format!(
                        "{}:{line}",
                        file.strip_prefix(&root).unwrap().display()
                    ));
                }
            }
        }
        assert!(
            bare.is_empty(),
            "a command that sets PATH names a bare program: {bare:?}"
        );
    }

    #[test]
    fn gp13396c_the_first_git_on_the_path_runs() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let first = script(one.path(), "git");
        script(two.path(), "git");
        let path = std::env::join_paths([one.path(), two.path()]).unwrap();
        let out = Git::with_path(path)
            .output(one.path(), &["x"], None)
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            first.to_str().unwrap()
        );
    }
}
