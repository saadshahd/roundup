//! OC8788a: the Daemon holds each Agent's Worktree state and recomputes it only when that
//! Worktree's files, index or refs change, then sends it as an Event. WF8928a, WF8928b: each change
//! carries what moved to the Worktree's fold, which reads only that. WF8928g: GitHub is asked on the
//! Worktree's first keep, a push of its branch, an Agent's `gh` command, and while a check runs or
//! auto-merge is armed.
use super::*;
use crate::file_stream::{self, Handle, Scope, Stream};
use crate::pr_checks::Evidence;
use crate::worktree::{Changes, Fold, WorktreeError};
use contracts::agent::{WorktreeCi, WorktreeCiState, WorktreePr, WorktreeStateEvent};
use std::collections::HashSet;
use tokio::sync::{Notify, OwnedMutexGuard, Semaphore};

/// Changes arriving within this window recompute once.
const QUIET: Duration = Duration::from_millis(250);
/// While a check runs or auto-merge is armed on a kept branch, GitHub is asked again this often.
const PENDING: Duration = Duration::from_secs(60);
const FOLDS: usize = 3;

struct Kept {
    record: contracts::agent::Worktree,
    state: WorktreeState,
    /// None where `git2` cannot read the repository: `Git::state_of` reads it then.
    fold: Option<Arc<Mutex<Fold>>>,
    _watches: Vec<Handle>,
}

#[derive(Default)]
pub(super) struct Holds {
    kept: Mutex<HashMap<String, Kept>>,
    dirty: Mutex<HashMap<String, Changes>>,
    /// Worktrees whose GitHub state is to be asked, and those being asked now.
    asks: Mutex<HashSet<String>>,
    asking: Mutex<HashSet<String>>,
    /// Worktrees the worker has taken from `dirty` and has not yet folded: between the two a change
    /// shows in neither set.
    folding: Mutex<HashSet<String>>,
    remote_folders: Mutex<Vec<PathBuf>>,
    wake: Arc<Notify>,
    started: std::sync::OnceLock<()>,
    /// The Project's refs, watched once for every kept Worktree.
    refs: std::sync::OnceLock<Vec<Handle>>,
    /// The first Worktree `git2` could not read, logged once.
    unfolded: std::sync::OnceLock<()>,
    opening: Mutex<HashMap<String, Arc<Opening>>>,
    folds: Folds,
    #[cfg(test)]
    opens: Arc<std::sync::atomic::AtomicUsize>,
}

struct Folds(Arc<Semaphore>);

impl Default for Folds {
    fn default() -> Self {
        Self(Arc::new(Semaphore::new(FOLDS)))
    }
}

#[derive(Default)]
struct Opening {
    gate: Arc<tokio::sync::Mutex<()>>,
    failed: Mutex<Option<RpcError>>,
}

pub(super) struct FirstRead<'a> {
    holds: &'a Holds,
    id: String,
    opening: Arc<Opening>,
    _gate: OwnedMutexGuard<()>,
}

impl FirstRead<'_> {
    pub(super) fn fail(&self, err: &RpcError) {
        self.holds.forget(&self.id, &self.opening);
        *self
            .opening
            .failed
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(err.clone());
    }
}

impl Drop for FirstRead<'_> {
    fn drop(&mut self) {
        let mut opening = self.holds.opening.lock().unwrap_or_else(|e| e.into_inner());
        if opening
            .get(&self.id)
            .is_some_and(|open| Arc::ptr_eq(open, &self.opening) && Arc::strong_count(open) == 2)
        {
            opening.remove(&self.id);
        }
    }
}

impl Holds {
    fn forget(&self, id: &str, opening: &Arc<Opening>) {
        let mut map = self.opening.lock().unwrap_or_else(|e| e.into_inner());
        if map.get(id).is_some_and(|open| Arc::ptr_eq(open, opening)) {
            map.remove(id);
        }
    }

    pub(super) async fn first_read(&self, id: &str) -> Result<FirstRead<'_>, RpcError> {
        let opening = self
            .opening
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(id.to_owned())
            .or_default()
            .clone();
        let gate = opening.gate.clone().lock_owned().await;
        if let Some(err) = opening
            .failed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Err(err);
        }
        Ok(FirstRead {
            holds: self,
            id: id.to_owned(),
            opening,
            _gate: gate,
        })
    }

    pub(super) fn kept(
        &self,
        id: &str,
        record: &contracts::agent::Worktree,
    ) -> Option<WorktreeState> {
        let kept = self.kept.lock().unwrap_or_else(|e| e.into_inner());
        kept.get(id)
            .filter(|kept| &kept.record == record)
            .map(|kept| kept.state.clone())
    }

    /// Notes what moved in `id`'s Worktree, for the worker to fold.
    pub(super) fn mark(&self, id: &str, moved: impl FnOnce(&mut Changes)) {
        moved(
            self.dirty
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .entry(id.to_owned())
                .or_default(),
        );
        self.wake.notify_one();
    }

    /// WF8928g: asks GitHub for kept `id`'s branch once, on the worker.
    pub(super) fn ask(&self, id: &str) {
        if !self
            .kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(id)
        {
            return;
        }
        self.asks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_owned());
        self.wake.notify_one();
    }

    /// WF8928g: asks for each kept Worktree whose branch a reported remote folder now holds.
    fn ask_pushed_folders(&self) {
        let folders = std::mem::take(
            &mut *self
                .remote_folders
                .lock()
                .unwrap_or_else(|e| e.into_inner()),
        );
        let pushed: Vec<String> = self
            .kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, kept)| {
                folders
                    .iter()
                    .any(|folder| holds_remote_ref(folder, &kept.record.branch))
            })
            .map(|(id, _)| id.clone())
            .collect();
        for id in pushed {
            self.ask(&id);
        }
    }

    /// WF8928b: marks the refs of each kept Worktree whose branch or Base the ref at `path` is,
    /// or of every one for a remote ref or `packed-refs`. WF8928g: a pushed branch, a remote ref of
    /// the same name, is asked of GitHub once.
    fn mark_ref(&self, path: &Path, packed: bool) {
        let text = path.to_string_lossy();
        let remote = path.ancestors().any(|dir| dir.ends_with("refs/remotes"));
        let folder = remote && path.is_dir();
        if folder {
            self.remote_folders
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(path.to_owned());
        }
        let touched: Vec<(String, bool)> = self
            .kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter(|(_, kept)| {
                packed
                    || remote
                    || text.ends_with(&format!("refs/heads/{}", kept.record.branch))
                    || text.ends_with(&format!("refs/heads/{}", kept.record.base))
            })
            .map(|(id, kept)| {
                let pushed = remote && !folder && holds_remote_ref(path, &kept.record.branch);
                (id.clone(), pushed)
            })
            .collect();
        for (id, pushed) in &touched {
            self.mark(id, |changes| changes.refs = true);
            if *pushed {
                self.ask(id);
            }
        }
    }

    fn fold_of(&self, id: &str, record: &contracts::agent::Worktree) -> Option<Arc<Mutex<Fold>>> {
        self.kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
            .filter(|kept| &kept.record == record)
            .and_then(|kept| kept.fold.clone())
    }

    /// Reads `id`'s Worktree with `git` from now on.
    fn unfold(&self, id: &str) {
        if let Some(kept) = self
            .kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(id)
        {
            kept.fold = None;
        }
    }

    fn keep(&self, id: &str, kept: Kept) {
        self.kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_owned(), kept);
    }
}

/// Which changes of the Worktree's own files matter: build output and the Daemon's own folder do not.
fn counts(root: &Path, path: &Path) -> bool {
    let Ok(rest) = path.strip_prefix(root) else {
        return true;
    };
    !matches!(
        rest.components()
            .next()
            .and_then(|c| c.as_os_str().to_str()),
        Some("target" | "node_modules" | ".roundup")
    )
}

/// Whether `path`, below a `refs/remotes` folder, is `branch`'s remote ref or a folder holding one.
/// A recursive watch on Linux arms a new folder only after it is made, so a push may report the
/// folder alone, before its ref is written: the folder is read once changes stop, not on report.
fn holds_remote_ref(path: &Path, branch: &str) -> bool {
    if !path.is_dir() {
        return path.to_string_lossy().ends_with(&format!("/{branch}"));
    }
    let Some(remotes) = path.ancestors().find(|dir| dir.ends_with("refs/remotes")) else {
        return false;
    };
    std::fs::read_dir(remotes)
        .into_iter()
        .flatten()
        .flatten()
        .map(|remote| remote.path().join(branch))
        .any(|r| r.starts_with(path) && r.is_file())
}

/// How a state read reaches git.
enum Read {
    /// WF8928: folds what moved into the Worktree's fold, then answers from it.
    Fold(Arc<Mutex<Fold>>, Changes),
    /// `Git::state_of`, where `git2` cannot read the repository; `fresh` runs git whatever moved.
    Git { fresh: bool },
}

fn joined(err: tokio::task::JoinError) -> RpcError {
    WorktreeError::Failed(err.to_string()).into()
}

impl Shared {
    pub(super) fn worktree_of(
        &self,
        wire: &str,
    ) -> Result<Option<crate::worktree::Worktree>, RpcError> {
        let rail = self.rail();
        Ok(rail.worktree_of(&rail.node(crate::rail::agent_id(wire)?)?)?)
    }

    /// The first read of `id`'s Worktree: its fold, opened in full, or `git` where `git2` cannot
    /// read it, which is logged once.
    pub(super) async fn first_worktree_state(
        &self,
        id: &str,
        fresh: bool,
    ) -> Result<(WorktreeState, Option<Arc<Mutex<Fold>>>), RpcError> {
        let Some(record) = self.node(id)?.worktree() else {
            return Err(RpcError::new(code::NOT_FOUND, format!("no_worktree: {id}")));
        };
        let location = self.rail().worktree_location(crate::rail::agent_id(id)?)?;
        let (git, _) = self.git.at(location.as_ref(), &self.project_dir);
        let worktree = worktree::Worktree::of(id, &record, location);
        #[cfg(test)]
        let opens = self.worktree_holds.opens.clone();
        let opened = self
            .on_fold(move || {
                #[cfg(test)]
                opens.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                git.fold(&worktree)
            })
            .await?;
        match opened {
            Ok(fold) => {
                let fold = Arc::new(Mutex::new(fold));
                let read = Read::Fold(fold.clone(), Changes::default());
                Ok((self.compute_worktree_state(id, read).await?, Some(fold)))
            }
            Err(why) => {
                self.worktree_holds.unfolded.get_or_init(|| {
                    log::warn!(
                        "worktree fold: git2 cannot read {}: {why}; git reads it",
                        record.path
                    );
                });
                let state = self.compute_worktree_state(id, Read::Git { fresh }).await?;
                Ok((state, None))
            }
        }
    }

    async fn on_fold<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, RpcError> {
        let place = self
            .worktree_holds
            .folds
            .0
            .clone()
            .acquire_owned()
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?;
        tokio::task::spawn_blocking(move || {
            let _place = place;
            work()
        })
        .await
        .map_err(joined)
    }

    /// The fold's state and branch tip once it folded `changes`; none, and `git` reads the
    /// Worktree from then on, when `git2` failed.
    async fn folded(
        &self,
        id: &str,
        record: &contracts::agent::Worktree,
        fold: Arc<Mutex<Fold>>,
        changes: Changes,
    ) -> Result<Option<(WorktreeState, Option<String>)>, RpcError> {
        let folded = self
            .on_fold(move || {
                let mut fold = fold.lock().unwrap_or_else(|e| e.into_inner());
                fold.apply(&changes)
                    .map(|()| (fold.state(), fold.branch_tip()))
            })
            .await?;
        Ok(folded
            .inspect_err(|err| {
                log::warn!("worktree fold: {}: {err}; git reads it", record.path);
                self.worktree_holds.unfold(id);
            })
            .ok())
    }

    /// G3: the Worktree's state from git and the GitHub fold. Reads only; starts no `gh`.
    async fn compute_worktree_state(
        &self,
        id: &str,
        read: Read,
    ) -> Result<WorktreeState, RpcError> {
        let record = self.node(id)?.worktree();
        let Some(record) = record else {
            return Err(RpcError::new(code::NOT_FOUND, format!("no_worktree: {id}")));
        };
        let (folded, fresh) = match read {
            Read::Fold(fold, changes) => (self.folded(id, &record, fold, changes).await?, true),
            Read::Git { fresh } => (None, fresh),
        };
        let (mut state, head) = match folded {
            Some(folded) => folded,
            None => {
                let location = self.rail().worktree_location(crate::rail::agent_id(id)?)?;
                let (git, project) = self.git.bounded().at(location.as_ref(), &self.project_dir);
                let agent = id.to_owned();
                let worktree = worktree::Worktree::of(id, &record, location);
                tokio::task::spawn_blocking(move || {
                    let state = git.state_of(&project, &agent, &worktree, fresh)?;
                    let head = git.reference(&project, &format!("refs/heads/{}", worktree.branch));
                    Ok::<_, RpcError>((state, head.ok().flatten()))
                })
                .await
                .map_err(joined)??
            }
        };
        // A local read can outlive replacement: never attach the replacement's facts to it.
        if self.node(id)?.worktree() != Some(record.clone()) {
            return Err(RpcError::new(code::NOT_FOUND, "Worktree identity changed"));
        }
        if let Some(github) = self.github.folded(id) {
            with_github(&mut state, &github, head.as_deref());
        }
        Ok(state)
    }

    /// Keeps `state` for `id`, watches its Worktree, and asks GitHub for its branch once.
    pub(super) fn hold_worktree(
        &self,
        id: &str,
        record: contracts::agent::Worktree,
        state: WorktreeState,
        fold: Option<Arc<Mutex<Fold>>>,
    ) {
        self.hold_worktree_on(None, id, record, state, fold);
    }

    pub(super) fn hold_worktree_on(
        &self,
        stream: Option<&Stream>,
        id: &str,
        record: contracts::agent::Worktree,
        state: WorktreeState,
        fold: Option<Arc<Mutex<Fold>>>,
    ) {
        let Some(me) = self.me.upgrade() else {
            return;
        };
        let stream = match stream {
            Some(stream) => stream,
            None => file_stream::shared(),
        };
        let watches = me.watch_worktree(stream, id, &record);
        self.worktree_holds.refs.get_or_init(|| me.watch_refs());
        self.worktree_holds.keep(
            id,
            Kept {
                record,
                state,
                fold,
                _watches: watches,
            },
        );
        let holds = &self.worktree_holds;
        holds.started.get_or_init(|| {
            tokio::spawn(worker(self.me.clone(), holds.wake.clone()));
        });
        holds.mark(id, |changes| changes.rescan = true);
        holds.ask(id);
    }

    fn watch_worktree(
        self: &Arc<Self>,
        stream: &Stream,
        id: &str,
        record: &contracts::agent::Worktree,
    ) -> Vec<Handle> {
        let root = PathBuf::from(&record.path);
        let root = root.canonicalize().unwrap_or(root);
        let gitdir = std::fs::read_to_string(root.join(".git"))
            .ok()
            .and_then(|text| {
                text.strip_prefix("gitdir:")
                    .map(|dir| PathBuf::from(dir.trim()))
            });
        let (me, mark_id, files) = (Arc::downgrade(self), id.to_owned(), root.clone());
        let moves = self.git.count_moves(&root);
        let mut watches = vec![stream.register(&root, Scope::Tree, move |change| {
            moves.fetch_add(1, Ordering::SeqCst);
            if counts(&files, &change.path)
                && let Some(me) = me.upgrade()
            {
                me.worktree_holds.mark(&mark_id, |changes| {
                    if change.rescan {
                        changes.rescan = true;
                    } else {
                        changes.note_path(&change.path);
                    }
                });
            }
        })];
        if let Some(gitdir) = gitdir {
            let (me, mark_id, dir) = (Arc::downgrade(self), id.to_owned(), gitdir.clone());
            watches.push(stream.register(&gitdir, Scope::Folder, move |change| {
                let name = change.path.file_name().and_then(|n| n.to_str());
                if matches!(name, Some("index" | "HEAD"))
                    && change.path.parent() == Some(dir.as_path())
                    && let Some(me) = me.upgrade()
                {
                    me.worktree_holds.mark(&mark_id, |changes| match name {
                        Some("index") => changes.index = true,
                        _ => changes.refs = true,
                    });
                }
            }));
        }
        watches
    }

    /// One watch of the Project's refs for every kept Worktree: a change marks each whose branch
    /// or base moved, or all of them for a remote ref.
    fn watch_refs(self: &Arc<Self>) -> Vec<Handle> {
        let common = self.project_dir.join(".git");
        let stream = file_stream::shared();
        let react = |me: Weak<Shared>, packed: bool| {
            move |change: &file_stream::Change| {
                if let Some(me) = me.upgrade() {
                    me.worktree_holds.mark_ref(&change.path, packed);
                }
            }
        };
        vec![
            stream.register(
                &common.join("refs"),
                Scope::Tree,
                react(self.me.clone(), false),
            ),
            stream.register(&common, Scope::Folder, {
                let packed = react(self.me.clone(), true);
                move |change| {
                    if change.path.file_name().and_then(|n| n.to_str()) == Some("packed-refs") {
                        packed(change);
                    }
                }
            }),
        ]
    }
}

/// WF8928g: the GitHub fold's facts on the wire. A fact is stale when it is older than its last ask,
/// and the evidence also when it names a head other than the branch's `head`.
fn with_github(state: &mut WorktreeState, github: &github_fold::Folded, head: Option<&str>) {
    let behind = github.behind;
    let moved = github
        .evidence
        .as_ref()
        .is_some_and(|evidence| match evidence {
            Evidence::Complete(read) | Evidence::Pending(read) => head != Some(read.head.as_str()),
            Evidence::Incomplete(_) => false,
        });
    state.evidence = github
        .evidence
        .clone()
        .map(|evidence| worktree_wiring::evidence_wire(evidence, behind || moved));
    state.ci = github.ci.map(|value| WorktreeCi {
        state: match value {
            "passed" => WorktreeCiState::Passed,
            "failed" => WorktreeCiState::Failed,
            "running" => WorktreeCiState::Running,
            "no-ci" => WorktreeCiState::NoCi,
            "conflicts" => WorktreeCiState::Conflicts,
            _ => WorktreeCiState::Unknown,
        },
        stale: behind,
        read_at: github.read_at,
    });
    state.pr = github.pull.as_ref().and_then(|pull| {
        std::num::NonZeroU64::new(pull.number).map(|number| WorktreePr {
            number,
            stale: behind,
            draft: pull.draft,
            read_at: github.read_at,
            url: pull
                .html_url
                .starts_with("https://")
                .then(|| pull.html_url.clone()),
        })
    });
}

/// One worker for every kept Worktree: it sleeps until a change is marked, waits for the changes to
/// settle, recomputes each marked Worktree once, and sends the state when it differs. GitHub asks run
/// beside it, so a slow `gh` never holds a git change back; each marks its Worktree when it answers.
async fn worker(shared: Weak<Shared>, wake: Arc<Notify>) {
    let mut due: Option<tokio::time::Instant> = None;
    loop {
        let repoll = tokio::select! {
            () = wake.notified() => false,
            () = tokio::time::sleep_until(due.unwrap_or_else(tokio::time::Instant::now)), if due.is_some() => true,
        };
        if repoll {
            due = None;
            let Some(shared) = shared.upgrade() else {
                return;
            };
            for id in shared.pending_github() {
                shared.worktree_holds.ask(&id);
            }
        }
        while tokio::time::timeout(QUIET, wake.notified()).await.is_ok() {}
        let Some(shared) = shared.upgrade() else {
            return;
        };
        let holds = &shared.worktree_holds;
        let marked = {
            // Listed as folding before `dirty` is released, so no reader sees neither.
            let mut dirty = holds.dirty.lock().unwrap_or_else(|e| e.into_inner());
            holds
                .folding
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .extend(dirty.keys().cloned());
            std::mem::take(&mut *dirty)
        };
        for (id, changes) in marked {
            shared.recompute(&id, changes).await;
            holds
                .folding
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
        }
        holds.ask_pushed_folders();
        shared.start_asks();
        if shared.pending_github().is_empty() {
            due = None;
        } else if due.is_none() {
            due = Some(tokio::time::Instant::now() + PENDING);
        }
    }
}

impl Shared {
    pub(crate) fn worktree_prs(&self) -> Vec<(String, u64)> {
        let kept: Vec<String> = self
            .worktree_holds
            .kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        kept.into_iter()
            .filter_map(|id| {
                let number = self.github.folded(&id)?.pull?.number;
                Some((id, number))
            })
            .collect()
    }

    /// The kept Worktrees whose GitHub state a running check or armed auto-merge can still change.
    fn pending_github(&self) -> Vec<String> {
        let kept: Vec<String> = self
            .worktree_holds
            .kept
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .keys()
            .cloned()
            .collect();
        kept.into_iter()
            .filter(|id| self.github.folded(id).is_some_and(|f| f.pending()))
            .collect()
    }

    /// Starts each asked GitHub read not already running; one asked while its read runs waits for it.
    fn start_asks(&self) {
        let holds = &self.worktree_holds;
        let asks = std::mem::take(&mut *holds.asks.lock().unwrap_or_else(|e| e.into_inner()));
        for id in asks {
            let started = holds
                .asking
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.clone());
            if !started {
                holds
                    .asks
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .insert(id);
                continue;
            }
            let Some(record) = self.node(&id).ok().and_then(|node| node.worktree()) else {
                holds
                    .asking
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                continue;
            };
            let me = self.me.clone();
            let now = u64::try_from((self.clock)() / 1000).unwrap_or(0);
            tokio::spawn(async move {
                let asked = me.clone();
                let ask_id = id.clone();
                let result = tokio::task::spawn_blocking(move || {
                    if let Some(shared) = asked.upgrade() {
                        shared
                            .github
                            .ask(&ask_id, Path::new(&record.path), &record.branch, now);
                    }
                })
                .await;
                if let Err(err) = result {
                    log::warn!("agents: GitHub ask for {id} failed: {err}");
                }
                if let Some(shared) = me.upgrade() {
                    // Marked before the ask ends, so no moment shows neither.
                    let holds = &shared.worktree_holds;
                    holds.mark(&id, |_| {});
                    holds
                        .asking
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&id);
                }
            });
        }
    }
}

impl Shared {
    pub(super) async fn recompute(&self, id: &str, changes: Changes) {
        let Some(record) = self.node(id).ok().and_then(|node| node.worktree()) else {
            self.worktree_holds
                .kept
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(id);
            self.github.forget(id);
            return;
        };
        // A change signal asked: the tool-call marker of RWM1a is no reason to answer from before it.
        let read = match self.worktree_holds.fold_of(id, &record) {
            Some(fold) => Read::Fold(fold, changes),
            None => Read::Git { fresh: true },
        };
        let Ok(state) = self.compute_worktree_state(id, read).await else {
            return;
        };
        let changed = {
            let mut kept = self
                .worktree_holds
                .kept
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            match kept.get_mut(id) {
                Some(kept) if kept.record == record && kept.state != state => {
                    kept.state = state.clone();
                    true
                }
                _ => false,
            }
        };
        if changed {
            self.bus.emit(
                Actor::daemon(),
                EventData::AgentWorktreeState(Box::new(WorktreeStateEvent {
                    id: id.to_owned(),
                    state,
                })),
            );
        }
    }
}

#[cfg(test)]
#[path = "worktree_hold_tests.rs"]
mod scenarios;

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn folded(holds: &Holds) {
        let marked = std::mem::take(&mut *holds.dirty.lock().unwrap());
        for (id, changes) in marked {
            let fold = holds.kept.lock().unwrap()[&id].fold.clone().unwrap();
            fold.lock().unwrap().apply(&changes).unwrap();
        }
    }

    #[test]
    fn wf8928b_ref_move_refolds_one_branch() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let repo = worktree::repository(&root.join("project"));
        let holds = Holds::default();
        for name in ["a", "b"] {
            let path = root.join(name);
            repo.worktree(name, &path, None).unwrap();
            let record = contracts::agent::Worktree {
                path: path.to_string_lossy().into_owned(),
                branch: name.into(),
                base: "main".into(),
                adopted: false,
            };
            let fold = worktree::Git::with_path("")
                .fold(&worktree::Worktree::of(name, &record, None))
                .unwrap();
            let kept = Kept {
                record,
                state: fold.state(),
                fold: Some(Arc::new(Mutex::new(fold))),
                _watches: Vec::new(),
            };
            holds.keep(name, kept);
        }
        let edited = root.join("a/edited.txt");
        std::fs::write(&edited, "x").unwrap();
        holds.mark("a", |changes| {
            changes.paths.insert(edited);
        });
        folded(&holds);
        let fold = |name: &str| holds.kept.lock().unwrap()[name].fold.clone().unwrap();
        let (a, b) = (fold("a"), fold("b"));
        let before = (a.lock().unwrap().reads(), b.lock().unwrap().reads());

        let tip = repo
            .find_reference("refs/heads/a")
            .unwrap()
            .peel_to_commit()
            .unwrap();
        let who = git2::Signature::now("t", "t@t").unwrap();
        repo.commit(
            Some("refs/heads/a"),
            &who,
            &who,
            "a",
            &tip.tree().unwrap(),
            &[&tip],
        )
        .unwrap();
        holds.mark_ref(&root.join("project/.git/refs/heads/a"), false);
        let marked: Vec<String> = holds.dirty.lock().unwrap().keys().cloned().collect();
        assert_eq!(marked, ["a"]);
        folded(&holds);

        let (a, b) = (a.lock().unwrap(), b.lock().unwrap());
        let read = a.reads();
        assert_eq!(read.counts, before.0.counts + 1);
        assert_eq!((read.paths, read.scans), (before.0.paths, before.0.scans));
        assert_eq!(b.reads(), before.1);
        assert_eq!((a.state().ahead, a.state().dirty), (1, true));
        assert_eq!((b.state().ahead, b.state().dirty), (0, false));
    }
}
