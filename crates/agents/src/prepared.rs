use std::process::Stdio;

use contracts::project::Prepared;

use super::*;
use crate::core::here;
use crate::worktree_wiring::real_paths;

const SETUP_TIMEOUT: Duration = Duration::from_secs(3600);
const TAIL_LINES: usize = 20;
const TAIL_BYTES: usize = 16 * 1024;

pub(crate) struct Group(pub(crate) rustix::process::Pid);

impl Drop for Group {
    fn drop(&mut self) {
        let _ = rustix::process::kill_process_group(self.0, rustix::process::Signal::KILL);
    }
}

fn tail(text: &[u8]) -> String {
    let text = String::from_utf8_lossy(text);
    let lines: Vec<&str> = text.lines().collect();
    let skip = lines.len().saturating_sub(TAIL_LINES);
    let kept = lines
        .iter()
        .skip(skip)
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let start = kept.len().saturating_sub(TAIL_BYTES);
    kept.char_indices()
        .skip_while(|(at, _)| *at < start)
        .map(|(_, c)| c)
        .collect()
}

async fn run_command(
    phase: &str,
    dir: &Path,
    command: &str,
    timeout: Duration,
) -> Result<(), String> {
    let failure = |status: Option<i32>, why: &str, output: &[u8]| {
        format!(
            "prepared_failed: phase={phase} path={} status={} reason={why}\n{}",
            dir.display(),
            status.map_or("none".into(), |code| code.to_string()),
            tail(output)
        )
    };
    let spawn_failed = |err: String| failure(None, &format!("could not run: {err}"), b"");
    let mut output = tempfile::tempfile().map_err(|err| spawn_failed(err.to_string()))?;
    let mut child = rpc::busy::async_command("sh")
        .arg("-c")
        .arg(command)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::from(
            output
                .try_clone()
                .map_err(|err| spawn_failed(err.to_string()))?,
        ))
        .stderr(Stdio::from(
            output
                .try_clone()
                .map_err(|err| spawn_failed(err.to_string()))?,
        ))
        .process_group(0)
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| spawn_failed(err.to_string()))?;
    let _group = child
        .id()
        .and_then(|pid| i32::try_from(pid).ok())
        .and_then(rustix::process::Pid::from_raw)
        .map(Group);
    let waited = tokio::time::timeout(timeout, child.wait()).await;
    let read = |file: &mut std::fs::File| {
        use std::io::{Read, Seek};
        let mut bytes = Vec::new();
        let _ = file.rewind();
        let _ = file.read_to_end(&mut bytes);
        bytes
    };
    match waited {
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(status)) => Err(failure(status.code(), "nonzero exit", &read(&mut output))),
        Ok(Err(err)) => Err(failure(None, &err.to_string(), &read(&mut output))),
        Err(_) => {
            let _ = child.kill().await;
            let why = format!("timeout after {} ms", timeout.as_millis());
            Err(failure(None, &why, &read(&mut output)))
        }
    }
}

fn invalid(message: impl Into<String>) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, message)
}

impl crate::core::State<'_> {
    pub(super) fn prepared_mode(&self) -> Result<Option<Prepared>, RpcError> {
        let rail = self.rail();
        if !rail.get_worktrees()?.on {
            return Ok(None);
        }
        let prepared = rail.get_prepared()?;
        Ok((!prepared.enrolled.is_empty()).then_some(prepared))
    }
}

impl Agents {
    pub(super) async fn set_prepared(&self, prepared: Prepared) -> Result<(), RpcError> {
        if prepared.readiness.as_deref() == Some("") || prepared.setup.as_deref() == Some("") {
            return Err(invalid("readiness and setup must not be empty"));
        }
        if prepared.timeout_ms == Some(0) {
            return Err(invalid("timeout_ms must be positive"));
        }
        let enrolling = !prepared.enrolled.is_empty();
        if enrolling && (prepared.readiness.is_none() || prepared.timeout_ms.is_none()) {
            return Err(invalid(
                "prepared_readiness_missing: enrolling needs a readiness command and a positive timeout_ms",
            ));
        }
        let (previous, kept) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let rail = state.rail();
                if enrolling && !rail.get_worktrees()?.on {
                    return Err(invalid(
                        "worktrees_off: turn the worktrees setting on first",
                    ));
                }
                let previous = rail.get_prepared()?.enrolled;
                let mut owned = Vec::new();
                for path in &previous {
                    if rail.worktree_owner_of(path)?.is_some() {
                        owned.push(path.clone());
                    }
                }
                Ok((previous, owned))
            })
            .await?;
        let (git, project, wanted, parked) = (
            self.shared.git.bounded(),
            self.project_dir().to_owned(),
            prepared.enrolled.clone(),
            previous,
        );
        let canonical = crate::lane::unlaned()
            .joined(move || {
                let mut canonical: Vec<PathBuf> = Vec::new();
                for path in &wanted {
                    let path = Path::new(path);
                    if !path.is_absolute() {
                        return Err(invalid(format!("path {} is not absolute", path.display())));
                    }
                    let resolved = if parked.iter().any(|parked| Path::new(parked) == path) {
                        path.canonicalize()
                            .map_err(|err| invalid(format!("{}: {err}", path.display())))?
                    } else {
                        git.check_prepared(&project, path).map_err(|reason| {
                            invalid(format!("prepared_rejected: {}: {reason}", path.display()))
                        })?
                    };
                    if canonical.contains(&resolved) {
                        return Err(invalid(format!(
                            "prepared_rejected: {}: duplicate_path",
                            path.display()
                        )));
                    }
                    canonical.push(resolved);
                }
                Ok(canonical)
            })
            .await
            .map_err(RpcError::internal)??;
        let wanted: Vec<String> = canonical
            .iter()
            .map(|path| path.to_string_lossy().into_owned())
            .collect();
        if let Some(path) = kept.iter().find(|path| !wanted.contains(path)) {
            return Err(RpcError::conflict(format!("prepared_in_use: {path}")));
        }
        let stored = Prepared {
            enrolled: wanted,
            ..prepared
        };
        self.shared
            .on_state(here!(), move |state| state.rail().set_prepared(&stored))
            .await?;
        self.shared.git.set_enrolled(&canonical);
        Ok(())
    }

    pub(super) async fn prepare_directory(&self, path: &str) -> Result<(), RpcError> {
        let config = self
            .shared
            .on_state(here!(), |state| state.rail().get_prepared())
            .await?;
        let canonical = Path::new(path)
            .canonicalize()
            .map_err(|err| invalid(format!("{path}: {err}")))?;
        let key = canonical.to_string_lossy().into_owned();
        if !config.enrolled.contains(&key) {
            return Err(invalid(format!("not_enrolled: {path}")));
        }
        let (Some(readiness), Some(ms)) = (config.readiness.clone(), config.timeout_ms) else {
            return Err(invalid("prepared_readiness_missing"));
        };
        let Some(_preparing) = self.shared.git.begin_preparing(&canonical) else {
            return Err(RpcError::conflict(format!("prepared_busy: {key}")));
        };
        let owner_key = key.clone();
        let owned = self
            .shared
            .on_state(here!(), move |state| {
                state.rail().worktree_owner_of(&owner_key)
            })
            .await?;
        if owned.is_some() {
            return Err(RpcError::conflict(format!("prepared_in_use: {key}")));
        }
        let (git, project, checked) = (
            self.shared.git.bounded(),
            self.project_dir().to_owned(),
            canonical.clone(),
        );
        crate::lane::unlaned()
            .joined(move || git.check_prepared(&project, &checked))
            .await
            .map_err(RpcError::internal)?
            .map_err(|reason| RpcError::conflict(format!("prepared_rejected: {key}: {reason}")))?;
        let mut outcome = Ok(());
        if let Some(setup) = &config.setup {
            outcome = run_command("setup", &canonical, setup, SETUP_TIMEOUT).await;
        }
        if outcome.is_ok() {
            outcome = run_command(
                "readiness",
                &canonical,
                &readiness,
                Duration::from_millis(ms),
            )
            .await;
        }
        match outcome {
            Ok(()) => Ok(self
                .shared
                .on_state(here!(), move |state| {
                    state.rail().set_prepared_unavailable(&key, None)
                })
                .await?),
            Err(message) => {
                let first = message.lines().next().unwrap_or_default().to_owned();
                self.shared
                    .on_state(here!(), move |state| {
                        state.rail().set_prepared_unavailable(&key, Some(&first))
                    })
                    .await?;
                Err(RpcError::internal(message))
            }
        }
    }

    pub(super) async fn assign_prepared(
        &self,
        id: &str,
        cwd: &Path,
        config: Prepared,
    ) -> Result<(PathBuf, worktree::Worktree), RpcError> {
        let project = self.project_dir().to_owned();
        let (real_project, real_cwd) =
            real_paths(&self.shared.git, &project, cwd, &self.worktree_roots()?)?;
        let (Some(readiness), Some(ms)) = (config.readiness.clone(), config.timeout_ms) else {
            return Err(invalid("prepared_readiness_missing"));
        };
        let node = crate::rail::agent_id(id)?;
        self.shared
            .on_state(here!(), move |state| state.rail().resource_node(node))
            .await?;
        let (git, plan_project, plan_id) =
            (self.shared.git.bounded(), project.clone(), id.to_owned());
        let plan = crate::lane::unlaned()
            .joined(move || git.plan(&plan_project, &plan_id))
            .await
            .map_err(RpcError::internal)??;
        let mut reasons = Vec::new();
        for dir in &config.enrolled {
            let path = PathBuf::from(dir);
            let mut plan = plan.clone();
            plan.worktree.path = path.clone();
            let unavailable = dir.clone();
            let why = self
                .shared
                .on_state(here!(), move |state| {
                    state.rail().prepared_unavailable(&unavailable)
                })
                .await?;
            if let Some(why) = why {
                reasons.push(format!("{dir}: unavailable: {why}"));
                continue;
            }
            if self.shared.git.is_preparing(&path) {
                reasons.push(format!("{dir}: preparing"));
                continue;
            }
            let (reserved_plan, reserved_for) = (plan.clone(), crate::rail::agent_id(id)?);
            let reserved = self
                .shared
                .on_state(here!(), move |state| {
                    state.rail().reserve_prepared(reserved_for, &reserved_plan)
                })
                .await?;
            if !reserved {
                reasons.push(format!("{dir}: used by an Agent"));
                continue;
            }
            if self.shared.git.is_preparing(&path) {
                self.release_prepared(id).await;
                reasons.push(format!("{dir}: preparing"));
                continue;
            }
            let (git, guarded_project, guarded) =
                (self.shared.git.bounded(), project.clone(), path.clone());
            let guard = crate::lane::unlaned()
                .joined(move || git.check_prepared(&guarded_project, &guarded))
                .await
                .map_err(RpcError::internal)?;
            if let Err(reason) = guard {
                self.release_prepared(id).await;
                reasons.push(format!("{dir}: {reason}"));
                continue;
            }
            let (git, assign_project, assigned) =
                (self.shared.git.bounded(), project.clone(), plan.clone());
            let switched = crate::lane::unlaned()
                .joined(move || git.assign_prepared(&assign_project, &assigned))
                .await
                .map_err(RpcError::internal)?;
            if let Err(err) = switched {
                self.undo_prepared(id, &plan).await;
                return Err(err);
            }
            if let Err(message) =
                run_command("readiness", &path, &readiness, Duration::from_millis(ms)).await
            {
                let first = message.lines().next().unwrap_or_default().to_owned();
                let unavailable = dir.clone();
                report_undo(
                    "mark the directory unavailable",
                    self.shared
                        .on_state(here!(), move |state| {
                            state
                                .rail()
                                .set_prepared_unavailable(&unavailable, Some(&first))
                        })
                        .await,
                );
                self.undo_prepared(id, &plan).await;
                return Err(RpcError::internal(message));
            }
            let made = plan.worktree.clone();
            return match worktree::map_cwd(&real_project, &real_cwd, &made.path) {
                Some(mapped) if mapped.is_dir() => Ok((mapped, made)),
                _ => {
                    self.discard_worktree(id, made).await;
                    Err(invalid(format!(
                        "cwd_not_in_worktree: {} is not in the prepared directory",
                        cwd.display()
                    )))
                }
            };
        }
        Err(RpcError::conflict(format!(
            "no_prepared_directory: {}",
            reasons.join("; ")
        )))
    }

    async fn release_prepared(&self, id: &str) {
        let released = match crate::rail::agent_id(id) {
            Ok(agent) => {
                self.shared
                    .on_state(here!(), move |state| state.rail().clear_worktree(agent))
                    .await
            }
            Err(err) => Err(err),
        };
        report_undo("release the prepared directory", released);
    }

    async fn undo_prepared(&self, id: &str, plan: &worktree::Provision) {
        let (git, project) = self
            .shared
            .git
            .bounded()
            .at(plan.worktree.location.as_ref(), self.project_dir());
        let plan = plan.clone();
        match crate::lane::unlaned()
            .joined(move || git.recover(&project, &plan))
            .await
        {
            Ok(Ok(())) => self.release_prepared(id).await,
            Ok(Err(err)) => log::warn!("agents: prepared directory for {id} kept: {err}"),
            Err(err) => log::warn!("agents: prepared directory for {id} kept: {err}"),
        }
    }
}
