//! Git worktrees for Agents (G1/G2, `scenarios/worktrees.md`). The `git` command, run with
//! `rpc::busy::command` and no shell: `git worktree add` and `git branch` are the same
//! operations a user runs, and the user's own hooks and config apply (`docs/worktrees.md`).
//! `git2` stays rejected for writes (worktree add, rebase): its rebase reports conflicts
//! differently. Reads of a kept Worktree's state use it (`fold`, WF8928), falling back to `git`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use contracts::agent::WorktreeState;
use rpc::{RpcError, code};

/// What provisioning makes. `RailNode.worktree` (`contracts::agent::Worktree`) stores the same
/// three values as strings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worktree {
    pub path: PathBuf,
    pub branch: String,
    pub base: String,
    /// G11: the user's own worktree; no path here deletes its directory, branch or commits (G12).
    pub adopted: bool,
    pub location: Option<WorktreeLocation>,
    pub agent: Option<String>,
}

#[derive(Clone, Debug)]
pub struct Provision {
    pub worktree: Worktree,
    pub commit: String,
    pub owner: String,
}

impl Provision {
    /// The branch existed before this plan, so no failure path may delete it (HU8).
    fn keeps_branch(&self) -> bool {
        self.owner.contains("/existing-")
    }
}

impl Worktree {
    /// The Agent id the folder belongs to: the id it was made for when known (a taken Spare names
    /// none); else its folder is `agent-<id>` (`worktree_path`), whatever branch the record follows;
    /// the branch's `roundup/agent-<id>` name stands in for any other folder name.
    pub(crate) fn agent_key(&self) -> String {
        if let Some(agent) = &self.agent {
            return agent.clone();
        }
        self.path
            .file_name()
            .and_then(|name| name.to_str()?.strip_prefix("agent-"))
            .or_else(|| self.branch.strip_prefix("roundup/agent-"))
            .unwrap_or(&self.branch)
            .to_owned()
    }
}

impl Worktree {
    pub fn of(
        agent: &str,
        record: &contracts::agent::Worktree,
        location: Option<WorktreeLocation>,
    ) -> Self {
        Self {
            agent: Some(agent.to_owned()),
            path: PathBuf::from(&record.path),
            branch: record.branch.clone(),
            base: record.base.clone(),
            adopted: record.adopted,
            location,
        }
    }
}

/// How long an App-facing operation's `git` commands may take together.
const BOUND: Duration = Duration::from_secs(3);

pub const SPAWN_WORKTREE_BOUND: Duration = Duration::from_secs(20);

const SPAWN_STEP_BOUND: Duration = Duration::from_secs(28);

/// Runs one Project's `git`, one command at a time: `git worktree add` and the rest take the
/// repository's locks, and two Agents provisioned at once would otherwise fail on `index.lock`.
#[derive(Clone)]
pub struct Git {
    /// Resolves the `git` binary. A test prepends a wrapper's directory, with the real `PATH`
    /// after it, so every command the wrapper does not fake still reaches the real `git`.
    path: OsString,
    lock: Arc<(Mutex<bool>, Condvar)>,
    /// G2542: canonical paths of enrolled directories; removal and recovery retain them.
    enrolled: Arc<RwLock<Vec<PathBuf>>>,
    occupied: Arc<RwLock<Vec<PathBuf>>>,
    /// G2542c: directories a preparation is running in.
    busy: Arc<Mutex<Vec<PathBuf>>>,
    deadline: Option<Instant>,
    bound: Duration,
    spawn_bound: Duration,
    spawn_step_bound: Duration,
    step_end: Option<Instant>,
    forked: Arc<std::sync::atomic::AtomicBool>,
    brought: Arc<RwLock<(Vec<String>, Vec<PathBuf>)>>,
    /// MC30: the Machine the Project's folder is on; `None` is this Mac.
    machine: Arc<RwLock<Option<String>>>,
    host: Arc<RwLock<Option<Arc<dyn Machines>>>>,
    /// C7684d: files `repeat_scan` has read, over every scan this Git (and its readers) ran.
    scan_reads: Arc<std::sync::atomic::AtomicUsize>,
    /// DS9740c: each file's landed state with the stamp of the reads it came from.
    landed: Arc<Mutex<landed::Judged>>,
    commits: Arc<fold::facts::Commits>,
    /// CP5: the time one call-path trace has.
    call_limit: Duration,
    /// RA4: (build scripts and proc macros off, outgoing calls only) for Rust traces. Lean on, outgoing
    /// calls off: RA6's measurement cut time to the first answer by 93%, and incoming calls cost nothing.
    call_levers: (bool, bool),
    /// U7693: the time one remote-main call has, in place of 5 s (read) and 60 s (fetch).
    network_limit: Option<Duration>,
    /// U7960a: merge bases by (checkout, HEAD and reference commits).
    bases: Arc<Mutex<HashMap<(PathBuf, String), String>>>,
    /// WL8772a: where a new Worktree on this Mac goes, `<data>/worktrees`; `None` keeps it inside
    /// the Project folder.
    worktree_root: Option<PathBuf>,
    /// RWM1a: what each checkout's last `state_of` read answered.
    reads: Arc<reads::Reads>,
    shell: Option<OsString>,
}

/// One worktree as git lists it: its folder, its branch's short name, and its HEAD commit.
pub(super) struct Listed {
    pub(super) path: PathBuf,
    pub(super) branch: Option<String>,
    pub(super) head: Option<String>,
    /// The lock's reason, empty when it has none; `None` when the folder is not locked.
    pub(super) locked: Option<String>,
}

impl Git {
    pub fn from_env() -> Self {
        Self::with_path(std::env::var_os("PATH").unwrap_or_default())
    }

    pub fn with_path(path: impl Into<OsString>) -> Self {
        Self {
            path: path.into(),
            lock: Arc::new((Mutex::new(false), Condvar::new())),
            enrolled: Arc::new(RwLock::new(Vec::new())),
            occupied: Arc::new(RwLock::new(Vec::new())),
            busy: Arc::new(Mutex::new(Vec::new())),
            deadline: None,
            bound: BOUND,
            spawn_bound: crate::events::bound_from_env(
                "ROUNDUP_SPAWN_WORKTREE_BOUND_MS",
                SPAWN_WORKTREE_BOUND,
            ),
            spawn_step_bound: crate::events::bound_from_env(
                "ROUNDUP_SPAWN_STEP_BOUND_MS",
                SPAWN_STEP_BOUND,
            ),
            step_end: None,
            forked: Arc::default(),
            brought: Arc::default(),
            machine: Arc::default(),
            host: Arc::default(),
            scan_reads: Arc::default(),
            landed: Arc::default(),
            commits: Arc::default(),
            call_limit: call_paths::LIMIT,
            call_levers: (true, false),
            network_limit: None,
            bases: Arc::default(),
            worktree_root: None,
            reads: Arc::default(),
            shell: std::env::var_os("SHELL").filter(|s| !s.is_empty()),
        }
    }

    /// WL8772a: put each new Worktree on this Mac under `root`, outside its Project folder.
    #[must_use]
    pub fn with_worktree_root(mut self, root: PathBuf) -> Self {
        self.worktree_root = Some(root);
        self
    }

    /// Give each call-path trace `limit`, not the default: a test ends a silent server quickly.
    pub fn with_call_path_limit(mut self, limit: Duration) -> Self {
        self.call_limit = limit;
        self
    }

    /// Run Rust traces with the cost levers of RA4 on: a test reads how a reply names them.
    pub fn with_call_path_levers(mut self, lean: bool, outgoing_only: bool) -> Self {
        self.call_levers = (lean, outgoing_only);
        self
    }

    /// Give each remote-main call `limit`, not the default: a test ends a silent remote quickly.
    pub fn with_network_limit(mut self, limit: Duration) -> Self {
        self.network_limit = Some(limit);
        self
    }

    /// Give each `bounded` operation `bound`, not the default: a test that holds a command
    /// open while it observes something else must not race the product's budget.
    pub fn with_bound(mut self, bound: Duration) -> Self {
        self.bound = bound;
        self
    }

    pub fn with_spawn_bounds(mut self, planning: Duration, step: Duration) -> Self {
        self.spawn_bound = planning;
        self.spawn_step_bound = step;
        self
    }

    // Optional collection must never queue local git reads behind its own IO.
    pub(super) fn reader(&self) -> Self {
        Self {
            machine: self.machine.clone(),
            host: self.host.clone(),
            scan_reads: self.scan_reads.clone(),
            landed: self.landed.clone(),
            commits: self.commits.clone(),
            bases: self.bases.clone(),
            worktree_root: self.worktree_root.clone(),
            reads: self.reads.clone(),
            ..Self::with_path(self.path.clone())
        }
    }

    /// One budget covers lock acquisition and every command in an App-facing operation.
    pub(crate) fn bounded(&self) -> Self {
        Self {
            deadline: Some(Instant::now() + self.bound),
            ..self.clone()
        }
    }

    pub(crate) fn for_spawn_step(&self) -> Self {
        let now = Instant::now();
        Self {
            deadline: Some(now + self.spawn_bound),
            step_end: Some(now + self.spawn_step_bound),
            ..self.clone()
        }
    }

    /// G2a: a bounded operation's fresh budget for the steps after a command that ran past it.
    pub(crate) fn renewed(&self) -> Self {
        if let Some(end) = self.step_end {
            Self {
                deadline: Some(end),
                ..self.clone()
            }
        } else if self.deadline.is_some() {
            self.bounded()
        } else {
            self.clone()
        }
    }

    fn run(&self, project: &Path, args: &[&str]) -> Result<String, String> {
        let output = self.output(project, args, None)?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(if stderr.is_empty() {
                format!("git {} failed", args.join(" "))
            } else {
                stderr
            });
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    pub fn plan(&self, project: &Path, id: &str) -> Result<Provision, RpcError> {
        self.plan_on(project, id, None)
    }

    /// `plan`, on the caller's `branch` when given, which git must accept as a branch name.
    pub fn plan_on(
        &self,
        project: &Path,
        id: &str,
        branch: Option<&str>,
    ) -> Result<Provision, RpcError> {
        self.plan_from(project, id, branch, None)
    }

    pub fn plan_from(
        &self,
        project: &Path,
        id: &str,
        branch: Option<&str>,
        from: Option<&str>,
    ) -> Result<Provision, RpcError> {
        if let Some(branch) = branch {
            self.run(project, &["check-ref-format", "--branch", branch])
                .map_err(|_| invalid("bad_branch", branch))?;
        }
        let (mut commit, mut base) = self.base_head(project)?;
        let mut worktree = Worktree {
            path: self.worktree_path(project, id),
            branch: branch.map_or_else(|| format!("roundup/agent-{id}"), str::to_owned),
            base: String::new(),
            adopted: false,
            location: None,
            agent: Some(id.to_owned()),
        };
        let branch_ref = format!("refs/heads/{}", worktree.branch);
        let existing = self.reference(project, &branch_ref)?;
        if self.exists(&worktree.path) || (existing.is_some() && branch.is_none()) {
            return Err(failed("provisioning destination already exists"));
        }
        if existing.is_some()
            && self
                .registered_worktrees(project)?
                .iter()
                .any(|(_, checked_out)| checked_out.as_deref() == Some(&branch_ref))
        {
            return Err(invalid("branch_checked_out", &worktree.branch));
        }
        if existing.is_none()
            && branch.is_some()
            && let Some((cut, name)) = self.cut_point(project, from)?
        {
            commit = cut;
            base = name;
        }
        worktree.base = base;
        let commit = self.start_commit(project, &worktree.base, branch, existing.clone(), commit);
        // Provisioning can precede the first launch. A fresh ownership ref also prevents a
        // stale recovery plan from claiming a later reservation for the same Agent.
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(RpcError::internal)?;
        let ownership: String = nonce.iter().map(|byte| format!("{byte:02x}")).collect();
        Ok(Provision {
            worktree,
            commit,
            owner: format!(
                "refs/roundup/provisioning/{id}/{}{ownership}",
                if existing.is_some() { "existing-" } else { "" }
            ),
        })
    }

    pub fn provision(&self, project: &Path, plan: &Provision) -> Result<Worktree, RpcError> {
        self.provision_with(project, plan, None)
    }

    /// `provision`, taking the Spare Worktree at `spare` (HU83) in place of a new checkout.
    pub(crate) fn provision_from(
        &self,
        project: &Path,
        plan: &Provision,
        spare: &Path,
    ) -> Result<Worktree, RpcError> {
        self.provision_with(project, plan, Some(spare))
    }

    fn provision_with(
        &self,
        project: &Path,
        plan: &Provision,
        spare: Option<&Path>,
    ) -> Result<Worktree, RpcError> {
        self.refuse_in_fork(&plan.worktree)?;
        let create_branch = if plan.keeps_branch() {
            format!(
                "verify refs/heads/{} {}\n",
                plan.worktree.branch, plan.commit
            )
        } else {
            format!(
                "create refs/heads/{} {}\n",
                plan.worktree.branch, plan.commit
            )
        };
        let input = format!(
            "start\n{create_branch}create {} {}\nprepare\ncommit\n",
            plan.owner, plan.commit
        );
        let started = Instant::now();
        let branch_ref = format!("refs/heads/{}", plan.worktree.branch);
        let branched = self.update_refs(project, &input).and_then(|()| {
            if plan.keeps_branch() {
                return Ok(());
            }
            self.record_made(project, &plan.worktree, &branch_ref)
        });
        spawn_stage(plan.agent_id(), "branch", started, branched)?;
        let taking = Instant::now();
        let result = (|| {
            match spare {
                None => self
                    .run_while_changing(
                        project,
                        &[
                            "worktree",
                            "add",
                            &plan.worktree.path.to_string_lossy(),
                            &plan.worktree.branch,
                        ],
                        &plan.worktree.path,
                    )
                    .map(drop)
                    .and_then(|()| self.ensure_whole(&plan.worktree.path)),
                Some(_) => self.take_spare(plan),
            }
            .map_err(failed)?;
            let after = self.renewed();
            let exclude = after
                .run(project, &["rev-parse", "--git-path", "info/exclude"])
                .map_err(failed)?;
            if plan.worktree.path.starts_with(project) {
                exclude_worktrees(&after, &project.join(exclude)).map_err(failed)?;
            }
            Ok(plan.worktree.clone())
        })();
        let stage = if spare.is_some() { "take" } else { "add" };
        let result = spawn_stage(plan.agent_id(), stage, taking, result);
        if result.is_err() {
            self.renewed().recover(project, plan)?;
        }
        result
    }

    pub(super) fn reference(&self, dir: &Path, name: &str) -> Result<Option<String>, RpcError> {
        let output = self
            .output(dir, &["show-ref", "--verify", "--hash", name], None)
            .map_err(failed)?;
        if output.status.success() {
            return Ok(Some(String::from_utf8_lossy(&output.stdout).trim().into()));
        }
        if output.status.code() == Some(1) {
            return Ok(None);
        }
        // show-ref reports an absent exact ref as 128 on older Git versions.
        if !self
            .run(dir, &["for-each-ref", "--format=%(refname)", name])
            .map_err(failed)?
            .lines()
            .any(|line| line == name)
        {
            return Ok(None);
        }
        Err(failed(String::from_utf8_lossy(&output.stderr)))
    }

    fn update_refs(&self, project: &Path, input: &str) -> Result<(), RpcError> {
        let output = self
            .output(project, &["update-ref", "--stdin"], Some(input))
            .map_err(failed)?;
        if !output.status.success() {
            return Err(failed(String::from_utf8_lossy(&output.stderr)));
        }
        Ok(())
    }

    pub fn finish(&self, project: &Path, plan: &Provision) -> Result<(), RpcError> {
        self.refuse_in_fork(&plan.worktree)?;
        if let Some(owner) = self.reference(project, &plan.owner)? {
            if owner != plan.commit {
                return Err(failed("provisioning ownership changed"));
            }
            self.run(project, &["update-ref", "-d", &plan.owner, &plan.commit])
                .map_err(failed)?;
        }
        Ok(())
    }

    pub fn recover(&self, project: &Path, plan: &Provision) -> Result<(), RpcError> {
        self.refuse_in_fork(&plan.worktree)?;
        if self.is_enrolled(&plan.worktree.path) {
            return self.recover_prepared(project, plan);
        }
        let branch_ref = format!("refs/heads/{}", plan.worktree.branch);
        let branch = self.reference(project, &branch_ref)?;
        let owner = self.reference(project, &plan.owner)?;
        if owner.is_none() {
            if (branch.is_some() && !plan.keeps_branch()) || self.exists(&plan.worktree.path) {
                return Err(failed("unowned provisioning destination; preserving it"));
            }
            return Ok(());
        }
        if owner.as_deref() != Some(&plan.commit)
            || branch.as_ref().is_some_and(|head| head != &plan.commit)
        {
            return Err(failed(
                "provisioning ownership or branch changed; preserving it",
            ));
        }
        let expected_path = self.listed_path(&plan.worktree.path);
        let mut registered = None;
        for entry in self.listed(project)? {
            let reference = entry.branch.as_ref().map(|b| format!("refs/heads/{b}"));
            if entry.path == expected_path {
                if reference.as_deref() != Some(&branch_ref) {
                    return Err(failed("provisioning path belongs to another branch"));
                }
                registered = Some(entry);
            } else if reference.as_deref() == Some(&branch_ref) {
                return Err(failed("provisioning branch belongs to another path"));
            }
        }
        if self.exists(&plan.worktree.path) {
            if registered.is_none() {
                return Err(failed("provisioning path is not its registered Worktree"));
            }
            // A folder holding edits is refused; a clean or cut-short checkout goes.
            self.refuse_edited_checkout(plan)?;
        }
        if let Some(entry) = registered {
            // G2b: git locks a folder `initializing` until its checkout ends; any other lock is
            // someone's, and keeps the folder.
            if entry
                .locked
                .as_deref()
                .is_some_and(|lock| lock != "initializing")
            {
                return Err(failed("provisioning Worktree is locked; preserving it"));
            }
            // RM9142d: the folder's size never counts against the budget.
            self.drop_worktree(project, &plan.worktree.path, Some(&entry))?;
        }
        let after = self.renewed();
        if branch.is_some() && !plan.keeps_branch() {
            after.delete_branch(project, &branch_ref, &plan.commit)?;
            after.forget_made(project, &plan.worktree)?;
        }
        after.finish(project, plan)
    }

    /// G2b: refuse unless the plan's folder is a complete clean checkout or one cut short,
    /// holding only files of the plan's commit with some missing.
    fn refuse_edited_checkout(&self, plan: &Provision) -> Result<(), RpcError> {
        let folder = &plan.worktree.path;
        let status = || {
            self.run_raw(folder, &["status", "--porcelain"])
                .map_err(failed)
        };
        let first = status()?;
        if first.is_empty() {
            return Ok(());
        }
        // git writes the index last; with none, nobody staged anything there to lose.
        if !self.run(folder, &["ls-files"]).map_err(failed)?.is_empty() {
            return if first.lines().all(|line| line.starts_with(" D ")) {
                Ok(())
            } else {
                Err(failed("unfinished Worktree has edits; preserving it"))
            };
        }
        self.clear_empty_index_lock(folder);
        self.run(folder, &["read-tree", &plan.commit])
            .map_err(failed)?;
        if status()?.lines().all(|line| line.starts_with(" D ")) {
            Ok(())
        } else {
            Err(failed("unfinished Worktree has edits; preserving it"))
        }
    }

    /// A22, AF8717i: the folder the Agent resumes in. Whatever the folder holds or whichever
    /// branch it is on, it resumes as it is; the branch it is on is returned for the record when
    /// it differs (RB8811). A folder git lost track of is registered again, touching no working
    /// file; an adopted one (G12) never is. Only a folder that is gone refuses, after
    /// `make_again` had its turn: an adopted one's.
    pub fn verify_resumable(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<Option<String>, RpcError> {
        if !self.is_dir(&worktree.path) {
            return Err(WorktreeError::Gone(worktree.path.display().to_string()).into());
        }
        let entry = match self.listed_at(project, &worktree.path)? {
            Some(entry) => entry,
            None if worktree.adopted => return Ok(None),
            None => {
                self.repair_registration(project, worktree)?;
                self.listed_at(project, &worktree.path)?
                    .ok_or_else(|| failed("the folder is still not registered"))?
            }
        };
        Ok(entry.branch.filter(|branch| *branch != worktree.branch))
    }

    /// The worktree git lists at `path`, if any.
    pub(super) fn listed_at(
        &self,
        project: &Path,
        path: &Path,
    ) -> Result<Option<Listed>, RpcError> {
        let path = self.listed_path(path);
        Ok(self
            .listed(project)?
            .into_iter()
            .find(|entry| entry.path == path))
    }

    /// AF8717i: give a folder git no longer lists its registration back, as `git worktree
    /// repair` does for a moved one: a new administrative entry at a scratch path, its pointer
    /// written into the folder, then repaired to the folder. HEAD is the recorded branch, else the
    /// branch roundup made, else the Base; the index is read from HEAD. No working file changes.
    fn repair_registration(&self, project: &Path, worktree: &Worktree) -> Result<(), RpcError> {
        self.refuse_in_fork(worktree)?;
        let recorded = format!("refs/heads/{}", worktree.branch);
        let own = self.made_branch(project, worktree)?;
        let checked_out: Vec<String> = self
            .listed(project)?
            .into_iter()
            .filter_map(|entry| entry.branch.map(|b| format!("refs/heads/{b}")))
            .collect();
        let mut branch = None;
        for name in std::iter::once(&recorded).chain(own.as_ref()) {
            if !checked_out.contains(name) && self.reference(project, name)?.is_some() {
                branch = Some(name.clone());
                break;
            }
        }
        let start = match &branch {
            Some(name) => name.clone(),
            None => self
                .commit(project, &worktree.base)?
                .ok_or_else(|| failed("no commit to register the folder at"))?,
        };
        let scratch = tempfile::Builder::new()
            .prefix(".roundup-repair-")
            .tempdir_in(
                worktree
                    .path
                    .parent()
                    .ok_or_else(|| failed("Worktree has no parent"))?,
            )
            .map_err(failed)?;
        let staging = scratch.path().join("agent");
        self.run(
            project,
            &[
                "worktree",
                "add",
                "--no-checkout",
                "--detach",
                &staging.to_string_lossy(),
                &start,
            ],
        )
        .map_err(failed)?;
        let pointer = std::fs::read(staging.join(".git")).map_err(failed)?;
        std::fs::write(worktree.path.join(".git"), pointer).map_err(failed)?;
        self.run(
            project,
            &["worktree", "repair", &worktree.path.to_string_lossy()],
        )
        .map_err(failed)?;
        drop(scratch);
        if let Some(name) = &branch {
            self.run(&worktree.path, &["symbolic-ref", "HEAD", name])
                .map_err(failed)?;
        }
        self.run(&worktree.path, &["reset", "-q"]).map_err(failed)?;
        Ok(())
    }

    /// G3: `ahead` and `behind` between the Worktree's work and its Base, and whether the Worktree has
    /// changes outside `.roundup/`. Runs no command that writes.
    pub fn state(&self, project: &Path, worktree: &Worktree) -> Result<WorktreeState, RpcError> {
        if !self.is_dir(&worktree.path) {
            return Err(WorktreeError::Missing(worktree.path.display().to_string()).into());
        }
        let (behind, ahead) = self.commits(project, worktree)?;
        let (pending, landed) = self.leftovers(project, worktree, true)?;
        Ok(WorktreeState {
            ci: None,
            pr: None,
            integrated: None,
            evidence: None,
            ahead,
            behind,
            dirty: pending != 0,
            landed,
        })
    }

    /// LR8672b: the changed entries outside `.roundup/` the Base's upstream does not hold, and the
    /// paths it does.
    pub(super) fn leftovers(
        &self,
        project: &Path,
        worktree: &Worktree,
        read_only: bool,
    ) -> Result<(usize, Vec<String>), RpcError> {
        let entries = self.dirty_entries(worktree, read_only)?;
        let judged = match (
            self.upstream(project, &worktree.base),
            self.commit(project, &worktree.base)?,
        ) {
            (Some(upstream), Some(base)) if !entries.is_empty() => {
                self.landed_paths(&worktree.path, &base, &upstream, &entries)
            }
            _ => Default::default(),
        };
        let pending = entries
            .iter()
            .filter(|(path, _)| !judged.contains(path))
            .count();
        Ok((pending, judged.into_iter().collect()))
    }

    /// G3, G5: the commits the Base lacks and the commits the work lacks, counted from what git holds
    /// now. The work ends at the branch and at the folder's HEAD, so a deleted branch or a detached
    /// HEAD still counts its commits; a Base that is gone leaves every other branch, tag and remote
    /// as what the work is measured against. Nothing left to count is none.
    fn commits(&self, project: &Path, worktree: &Worktree) -> Result<(u32, u32), RpcError> {
        let tips = self.tips(project, worktree)?;
        if tips.is_empty() {
            return Ok((0, 0));
        }
        let count = |args: Vec<&str>| -> Result<u32, RpcError> {
            let mut command = vec!["rev-list", "--count"];
            command.extend(args);
            self.run(project, &command)
                .map_err(failed)?
                .trim()
                .parse()
                .map_err(failed)
        };
        let tips: Vec<&str> = tips.iter().map(String::as_str).collect();
        // LR8672a: a commit the Base's upstream holds by patch is not ahead.
        if let Some(upstream) = self.upstream(project, &worktree.base) {
            let mut unlanded = std::collections::BTreeSet::new();
            for tip in &tips {
                unlanded.extend(self.unlanded_commits(project, &upstream, tip)?);
            }
            let behind = match self.commit(project, &worktree.base)? {
                Some(base) => {
                    let mut behind = vec![base.as_str(), "--not"];
                    behind.extend(&tips);
                    count(behind)?
                }
                None => 0,
            };
            return Ok((behind, unlanded.len().try_into().unwrap_or(u32::MAX)));
        }
        match self.commit(project, &worktree.base)? {
            Some(base) => {
                let mut ahead = tips.clone();
                ahead.extend(["--not", base.as_str()]);
                let mut behind = vec![base.as_str(), "--not"];
                behind.extend(&tips);
                Ok((count(behind)?, count(ahead)?))
            }
            None => {
                let exclude = format!("--exclude={}", worktree.branch);
                let mut ahead = tips.clone();
                ahead.extend(["--not", &exclude, "--branches", "--remotes", "--tags"]);
                Ok((0, count(ahead)?))
            }
        }
    }

    /// The commits the folder's work ends at: its recorded branch, the branch roundup made and the
    /// folder's HEAD as git lists it, each once.
    pub(super) fn tips(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<Vec<String>, RpcError> {
        let mut tips = Vec::new();
        let named = [
            Some(format!("refs/heads/{}", worktree.branch)),
            self.made_branch(project, worktree)?,
        ];
        for name in named.iter().flatten() {
            tips.extend(self.reference(project, name)?);
        }
        tips.extend(
            self.listed_at(project, &worktree.path)?
                .and_then(|entry| entry.head),
        );
        let mut seen = std::collections::HashSet::new();
        tips.retain(|tip| seen.insert(tip.clone()));
        Ok(tips)
    }

    /// The commit `name` names, or nothing when git cannot resolve it.
    fn commit(&self, project: &Path, name: &str) -> Result<Option<String>, RpcError> {
        let output = self
            .output(
                project,
                &[
                    "rev-parse",
                    "--verify",
                    "--quiet",
                    &format!("{name}^{{commit}}"),
                ],
                None,
            )
            .map_err(failed)?;
        Ok(output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned()))
    }

    /// Whether the Worktree has a staged, unstaged or untracked change outside `.roundup/`.
    fn dirty(&self, worktree: &Worktree) -> Result<bool, RpcError> {
        Ok(!self.dirty_entries(worktree, true)?.is_empty())
    }

    /// The paths of the staged, unstaged and untracked changes outside `.roundup/`, with how each
    /// reads in the working copy.
    fn dirty_entries(
        &self,
        worktree: &Worktree,
        read_only: bool,
    ) -> Result<Vec<(String, contracts::agent::ChangedStatus)>, RpcError> {
        use contracts::agent::ChangedStatus;
        let mut args = vec!["status", "--porcelain", "-z", "--untracked-files=all"];
        if read_only {
            args.insert(0, "--no-optional-locks");
        }
        let status = self.run_raw(&worktree.path, &args).map_err(failed)?;
        let mut fields = status.split('\0').filter(|entry| !entry.is_empty());
        let mut entries = Vec::new();
        while let Some(entry) = fields.next() {
            if matches!(entry.as_bytes().first(), Some(b'R' | b'C'))
                || matches!(entry.as_bytes().get(1), Some(b'R' | b'C'))
            {
                fields.next();
            }
            if is_roundup_entry(entry) {
                continue;
            }
            let path = entry.get(3..).unwrap_or_default().to_owned();
            let kind = if entry.starts_with("??") {
                ChangedStatus::Untracked
            } else if entry.contains('D') && !worktree.path.join(&path).exists() {
                ChangedStatus::Deleted
            } else {
                ChangedStatus::Modified
            };
            entries.push((path, kind));
        }
        Ok(entries)
    }

    /// The entries the Worktree's directory changed, and the commits its work holds that the Base
    /// lacks. A directory already gone has no entries.
    pub fn unlanded(&self, project: &Path, worktree: &Worktree) -> Result<(usize, u64), RpcError> {
        // A folder git no longer lists, or whose `.git` pointer is gone, cannot be read; its files count as work to keep.
        let dirty = if !self.exists(&worktree.path) {
            0
        } else if self.listed_at(project, &worktree.path)?.is_some()
            && worktree.path.join(".git").exists()
        {
            self.leftovers(project, worktree, false)?.0
        } else {
            1
        };
        let (_, ahead) = self.commits(project, worktree)?;
        Ok((dirty, u64::from(ahead)))
    }

    /// G5, AF8717j: delete the Worktree's directory and the branch roundup made, whatever the
    /// folder holds or which branch it is on; a directory already gone is not an error, and only
    /// git's record of it is removed.
    pub fn discard(&self, project: &Path, worktree: &Worktree) -> Result<(), RpcError> {
        if self.never_removes(worktree) || self.is_occupied(&worktree.path) {
            return Ok(());
        }
        if self.is_enrolled(&worktree.path) {
            return self.discard_prepared(project, worktree);
        }
        let tip = self.made_tip(project, worktree)?;
        let (entry, made) = self.listing(project, worktree)?;
        self.drop_worktree(project, &worktree.path, entry.as_ref())?;
        self.delete_made(project, made.as_deref(), tip.as_deref())
    }

    pub(super) fn registered_worktrees(
        &self,
        project: &Path,
    ) -> Result<Vec<(PathBuf, Option<String>)>, RpcError> {
        Ok(self
            .listed(project)?
            .into_iter()
            .map(|entry| (entry.path, entry.branch.map(|b| format!("refs/heads/{b}"))))
            .collect())
    }

    /// Every worktree git lists for the Project's repository, the primary checkout first.
    pub(super) fn listed(&self, project: &Path) -> Result<Vec<Listed>, RpcError> {
        let listing = self
            .run(project, &["worktree", "list", "--porcelain", "-z"])
            .map_err(failed)?;
        Ok(listing
            .split("\0\0")
            .filter_map(|record| {
                let field = |name: &str| {
                    record
                        .split('\0')
                        .find_map(|value| value.strip_prefix(name))
                        .map(str::to_owned)
                };
                Some(Listed {
                    path: self.listed_path(Path::new(&field("worktree ")?)),
                    branch: field("branch refs/heads/"),
                    head: field("HEAD "),
                    locked: record.split('\0').find_map(|value| {
                        (value == "locked")
                            .then(String::new)
                            .or_else(|| value.strip_prefix("locked ").map(str::to_owned))
                    }),
                })
            })
            .collect())
    }
}

/// `path` as git lists it, even when the directory is gone: the nearest existing ancestor is
/// resolved (a symlinked temp directory) and the missing rest is appended.
pub(crate) fn canonical_path(path: &Path) -> PathBuf {
    if let Ok(resolved) = path.canonicalize() {
        return resolved;
    }
    match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => canonical_path(parent).join(name),
        _ => path.to_owned(),
    }
}

fn invalid(name: &str, detail: impl std::fmt::Display) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, format!("{name}: {detail}"))
}

fn failed(detail: impl std::fmt::Display) -> RpcError {
    WorktreeError::Failed(detail.to_string()).into()
}

mod clone;
mod error;
mod exclude;
mod fold;
mod fresh;
mod location;
pub use clone::Carry;
pub(crate) use error::{MISSING_REFUSAL, WorktreeError};
use exclude::exclude_worktrees;
#[cfg(test)]
pub(crate) use fold::Reads as FoldReads;
#[cfg(test)]
pub(crate) use fold::tests::repository;
pub(crate) use fold::{Changes, Fold};
pub use fresh::map_cwd;
pub(crate) use fresh::{spawn_stage, spawn_trace};
pub use location::WorktreeLocation;
pub(crate) use location::path_key;
mod adopt;
mod command;
#[cfg(test)]
mod ia8643;
mod remote;
#[cfg(test)]
mod rm9142;
pub use remote::Machines;
mod landed;
mod landing;
mod map;

mod prepared;
mod reads;
mod removal;
mod saved;
mod sweep;
pub use removal::{delete_aside, delete_aside_later};
pub use saved::saved_ref;
pub(crate) use sweep::{DISK_FLOOR, Entry, PathVolume};
mod spare;

mod call_paths;
mod ci_branch;
mod comparison;
mod owned;
pub use owned::Starts;
mod shell_calls;
pub use shell_calls::{Before, Listing};
mod remote_main;
mod repeat;
mod spots;
mod whole;
pub use spots::{MAX_SPOTS, PlacedSpot};

/// A `git status --porcelain` entry under `.roundup/`, which roundup writes and the user does not own.
fn is_roundup_entry(entry: &str) -> bool {
    entry
        .get(3..)
        .is_some_and(|path| path.starts_with(".roundup/"))
}
