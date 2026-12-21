//! RWM1a: `agent.worktreeState` runs git for a checkout only when something that can change its
//! answer moved since its last read of that checkout. The Daemon sees a move in what it already
//! has at each ask: the dates and sizes of the ref, index and log files under the checkout's git
//! directories, and the write and Bash tool calls of the Agent working in it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::SystemTime;

use contracts::agent::WorktreeState;
use rpc::RpcError;

use super::shell_calls::Listing;
use super::{Git, Worktree};

type Mark = Option<(SystemTime, u64)>;

#[derive(PartialEq)]
struct Stamp {
    branch: String,
    base: String,
    calls: u64,
    files: Vec<Mark>,
}

/// What each checkout's last read answered, and when it was taken.
#[derive(Default)]
pub(super) struct Reads {
    states: Mutex<HashMap<PathBuf, (Stamp, WorktreeState)>>,
    calls: Mutex<HashMap<String, u64>>,
    listings: Mutex<HashMap<PathBuf, Watched>>,
}

struct Watched {
    moves: Weak<AtomicU64>,
    kept: Option<(ListingStamp, Listing)>,
}

#[derive(Clone, PartialEq)]
pub(super) struct ListingStamp {
    moves: u64,
    base: String,
    index: Mark,
}

fn mark(path: &Path) -> Mark {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The directory a checkout's own git files are in, from its `.git` folder or `gitdir:` file.
fn git_dir(checkout: &Path) -> Option<PathBuf> {
    let dot = checkout.join(".git");
    if dot.is_dir() {
        return Some(dot);
    }
    let text = std::fs::read_to_string(&dot).ok()?;
    let target = text.lines().find_map(|line| line.strip_prefix("gitdir:"))?;
    Some(checkout.join(target.trim()))
}

/// The directory refs and config are in: the checkout's own when it has no `commondir` file.
fn common_dir(git_dir: &Path) -> PathBuf {
    match std::fs::read_to_string(git_dir.join("commondir")) {
        Ok(text) => git_dir.join(text.trim()),
        Err(_) => git_dir.to_owned(),
    }
}

/// The ref `base` tracks, as a path under the common directory, from the repository's config.
fn upstream_ref(config: &str, base: &str) -> Option<String> {
    let header = format!("[branch \"{base}\"]");
    let (mut inside, mut remote, mut merge) = (false, None, None);
    for line in config.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line == header;
        } else if inside && let Some((key, value)) = line.split_once('=') {
            match key.trim() {
                "remote" => remote = Some(value.trim()),
                "merge" => merge = Some(value.trim()),
                _ => {}
            }
        }
    }
    let branch = merge?.strip_prefix("refs/heads/")?;
    Some(match remote? {
        "." => format!("refs/heads/{branch}"),
        remote => format!("refs/remotes/{remote}/{branch}"),
    })
}

impl Reads {
    pub(super) fn note_call(&self, agent: &str) {
        *self
            .calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .entry(agent.to_owned())
            .or_default() += 1;
    }

    fn stamp(&self, agent: &str, worktree: &Worktree) -> Option<Stamp> {
        let git_dir = git_dir(&worktree.path)?;
        let common = common_dir(&git_dir);
        let config = std::fs::read_to_string(common.join("config")).unwrap_or_default();
        let mut refs = vec![
            format!("refs/heads/{}", worktree.branch),
            format!("refs/heads/{}", worktree.base),
        ];
        refs.extend(upstream_ref(&config, &worktree.base));
        let mut files = vec![
            mark(&git_dir.join("HEAD")),
            mark(&git_dir.join("index")),
            mark(&git_dir.join("logs/HEAD")),
            mark(&common.join("config")),
            mark(&common.join("packed-refs")),
        ];
        for name in refs {
            files.push(mark(&common.join(&name)));
            files.push(mark(&common.join("logs").join(&name)));
        }
        let calls = self
            .calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(agent)
            .copied()
            .unwrap_or_default();
        Some(Stamp {
            branch: worktree.branch.clone(),
            base: worktree.base.clone(),
            calls,
            files,
        })
    }
}

impl Git {
    pub(crate) fn count_moves(&self, top: &Path) -> Arc<AtomicU64> {
        let moves = Arc::new(AtomicU64::new(0));
        let mut listings = self
            .reads
            .listings
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        listings.retain(|_, watched| watched.moves.strong_count() > 0);
        listings.insert(
            top.to_owned(),
            Watched {
                moves: Arc::downgrade(&moves),
                kept: None,
            },
        );
        moves
    }

    pub(super) fn listing_stamp(&self, top: &Path, base: &str) -> Option<ListingStamp> {
        let moves = self
            .reads
            .listings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(top)?
            .moves
            .upgrade()?
            .load(Ordering::SeqCst);
        (moves > 0).then_some(ListingStamp {
            moves,
            base: base.to_owned(),
            index: mark(&git_dir(top)?.join("index")),
        })
    }

    pub(super) fn kept_listing(&self, top: &Path, stamp: &ListingStamp) -> Option<Listing> {
        let listings = self
            .reads
            .listings
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let (was, listing) = listings.get(top)?.kept.as_ref()?;
        (was == stamp).then(|| listing.clone())
    }

    pub(super) fn keep_listing(&self, top: &Path, stamp: ListingStamp, listing: &Listing) {
        if let Some(watched) = self
            .reads
            .listings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(top)
        {
            watched.kept = Some((stamp, listing.clone()));
        }
    }

    /// An Agent's write or Bash tool call finished: its checkout may have changed.
    pub fn note_tool_call(&self, agent: &str) {
        self.reads.note_call(agent);
    }

    /// RWM1a, RWM1b: `state`, but answered from the last read of this checkout when nothing that
    /// can change it moved since. `fresh` runs git whatever moved.
    pub fn state_of(
        &self,
        project: &Path,
        agent: &str,
        worktree: &Worktree,
        fresh: bool,
    ) -> Result<WorktreeState, RpcError> {
        if !matches!(self.remote(), Ok(None)) {
            return self.state(project, worktree);
        }
        // Taken before git runs, so a move during the read shows at the next one.
        let Some(stamp) = self.reads.stamp(agent, worktree) else {
            return self.state(project, worktree);
        };
        if !fresh
            && let Some((last, state)) = self
                .reads
                .states
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(&worktree.path)
            && *last == stamp
        {
            return Ok(state.clone());
        }
        let state = self.state(project, worktree)?;
        self.reads
            .states
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(worktree.path.clone(), (stamp, state.clone()));
        Ok(state)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A project with a worktree on `work`, and a `git` that logs each command it runs.
    struct Fixture {
        _dir: tempfile::TempDir,
        git: Git,
        project: PathBuf,
        worktree: Worktree,
        log: PathBuf,
    }

    impl Fixture {
        fn new() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let project = root.join("project");
            std::fs::create_dir(&project).unwrap();
            git(&project, &["init", "-q", "-b", "main"]);
            std::fs::write(project.join("a"), "a").unwrap();
            git(&project, &["add", "a"]);
            git(&project, &["commit", "-q", "-m", "first"]);
            let path = root.join("work");
            git(
                &project,
                &[
                    "worktree",
                    "add",
                    "-q",
                    "-b",
                    "work",
                    path.to_str().unwrap(),
                ],
            );
            let real = String::from_utf8(
                std::process::Command::new("which")
                    .arg("git")
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap();
            let (bin, log) = (root.join("bin"), root.join("git.log"));
            std::fs::create_dir(&bin).unwrap();
            std::fs::write(
                bin.join("git"),
                format!(
                    "#!/bin/sh\necho \"$@\" >> '{}'\nexec '{}' \"$@\"\n",
                    log.display(),
                    real.trim()
                ),
            )
            .unwrap();
            std::fs::set_permissions(bin.join("git"), std::fs::Permissions::from_mode(0o755))
                .unwrap();
            let mut search = std::ffi::OsString::from(&bin);
            search.push(":");
            search.push(std::env::var_os("PATH").unwrap());
            Self {
                git: Git::with_path(search),
                worktree: Worktree {
                    path,
                    branch: "work".into(),
                    base: "main".into(),
                    adopted: false,
                    agent: None,
                    location: None,
                },
                project,
                log,
                _dir: dir,
            }
        }

        /// The git commands the read runs, and its answer.
        fn read(&self, fresh: bool) -> (usize, WorktreeState) {
            let before = self.commands();
            let state = self
                .git
                .state_of(&self.project, "agent", &self.worktree, fresh)
                .unwrap();
            (self.commands() - before, state)
        }

        fn commands(&self) -> usize {
            std::fs::read_to_string(&self.log).map_or(0, |text| text.lines().count())
        }

        fn in_work(&self, args: &[&str]) {
            git(&self.worktree.path, args);
        }
    }

    /// Mtimes of files git writes in one second can match; keep each step apart.
    fn tick() {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }

    #[test]
    fn rwm1a_a_read_with_nothing_moved_runs_no_git() {
        let f = Fixture::new();
        let (first, state) = f.read(false);
        assert!(first > 0);
        assert_eq!((state.ahead, state.dirty), (0, false));
        assert_eq!(f.read(false).0, 0, "nothing moved");

        tick();
        std::fs::write(f.worktree.path.join("b"), "b").unwrap();
        f.in_work(&["add", "b"]);
        let (ran, state) = f.read(false);
        assert!(ran > 0, "a git add moves the index");
        assert!(state.dirty);
        assert_eq!(f.read(false).0, 0);

        tick();
        f.in_work(&["commit", "-q", "-m", "second"]);
        let (ran, state) = f.read(false);
        assert!(ran > 0, "a commit moves the branch");
        assert_eq!((state.ahead, state.dirty), (1, false));
        assert_eq!(f.read(false).0, 0);

        tick();
        git(
            &f.project,
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
        );
        git(&f.project, &["config", "remote.origin.url", "."]);
        git(
            &f.project,
            &[
                "config",
                "remote.origin.fetch",
                "+refs/heads/*:refs/remotes/origin/*",
            ],
        );
        git(&f.project, &["config", "branch.main.remote", "origin"]);
        git(
            &f.project,
            &["config", "branch.main.merge", "refs/heads/main"],
        );
        assert!(f.read(false).0 > 0, "an upstream set moves the config");
        assert_eq!(f.read(false).0, 0);
        tick();
        git(
            &f.project,
            &["update-ref", "refs/remotes/origin/main", "work"],
        );
        let (ran, state) = f.read(false);
        assert!(ran > 0, "a moved upstream ref");
        assert_eq!(state.ahead, 0, "origin/main holds the commit");
        assert_eq!(f.read(false).0, 0);

        f.git.note_tool_call("agent");
        assert!(f.read(false).0 > 0, "an Agent's write call");
        assert_eq!(f.read(false).0, 0);
    }

    #[test]
    fn rwm1b_fresh_reads_the_checkout() {
        let f = Fixture::new();
        assert!(!f.read(false).1.dirty);
        tick();
        std::fs::write(f.worktree.path.join("a"), "edited by hand").unwrap();
        assert!(!f.read(false).1.dirty, "a hand edit shows at the next move");
        let (ran, state) = f.read(true);
        assert!(ran > 0);
        assert!(state.dirty);
    }

    fn kinds(f: &Fixture, from: usize) -> std::collections::BTreeMap<String, usize> {
        let mut kinds = std::collections::BTreeMap::new();
        for line in std::fs::read_to_string(&f.log).unwrap().lines().skip(from) {
            let kind = line.split(' ').find(|word| !word.starts_with('-')).unwrap();
            *kinds.entry(kind.to_owned()).or_default() += 1;
        }
        kinds
    }

    #[test]
    fn dl11566c_a_hundred_calls_in_a_still_watched_worktree_list_it_once() {
        let f = Fixture::new();
        let top = f.worktree.path.clone();
        std::fs::write(top.join("b"), "b").unwrap();
        let moves = f.git.count_moves(&top);
        moves.fetch_add(1, Ordering::SeqCst);

        let first = f.git.list_before(&top, &[]);
        let ran = kinds(&f, 0);
        assert_eq!((ran["merge-base"], ran["diff"], ran["ls-files"]), (1, 1, 1));
        let after = f.commands();
        for _ in 0..99 {
            let again = f.git.list_before(&top, &[]);
            assert_eq!(again.starts, first.starts);
        }
        assert_eq!(f.commands(), after, "nothing moved");

        std::fs::write(top.join("c"), "c").unwrap();
        moves.fetch_add(1, Ordering::SeqCst);
        let before = f.git.list_before(&top, &[]);
        let ran = kinds(&f, after);
        assert_eq!((ran["diff"], ran["ls-files"]), (1, 1));
        assert!(!ran.contains_key("rev-parse") && !ran.contains_key("merge-base"));

        std::fs::write(top.join("d"), "d").unwrap();
        let changed = f.git.changed_since(&before);
        assert_eq!(changed, [top.join("d").display().to_string()]);
    }

    #[test]
    fn dl11566c_a_head_move_reads_the_base_again_once() {
        let f = Fixture::new();
        let top = f.worktree.path.clone();
        let moves = f.git.count_moves(&top);
        moves.fetch_add(1, Ordering::SeqCst);
        let old = f.git.list_before(&top, &[]).starts[0].1.clone();

        tick();
        std::fs::write(top.join("b"), "b").unwrap();
        f.in_work(&["add", "b"]);
        f.in_work(&["commit", "-q", "-m", "second"]);
        moves.fetch_add(1, Ordering::SeqCst);
        let from = f.commands();
        let head = f.git.list_before(&top, &[]).starts[0].1.clone();
        assert_ne!(head, old);
        assert_eq!(kinds(&f, from)["merge-base"], 1);
        let after = f.commands();
        f.git.list_before(&top, &[]);
        assert_eq!(f.commands(), after);
    }

    #[test]
    fn dl11566c_a_checkout_nobody_watches_is_listed_at_each_call() {
        let f = Fixture::new();
        let top = f.worktree.path.clone();
        let lists = || {
            let from = f.commands();
            f.git.list_before(&top, &[]);
            kinds(&f, from).contains_key("diff")
        };
        assert!(lists() && lists(), "no watch");
        let moves = f.git.count_moves(&top);
        assert!(lists() && lists(), "a watch that is not armed");
        moves.fetch_add(1, Ordering::SeqCst);
        assert!(lists() && !lists());
        drop(moves);
        assert!(lists() && lists(), "the watch ended");
    }
}
