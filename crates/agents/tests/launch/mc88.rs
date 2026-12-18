//! MC88 against a fake herdr-core: it records each command it is asked to run on Machine `m` and
//! runs it on this test's own disk, with a home folder of its own standing for `m`'s.

use super::*;
use agents::worktree::{Git, Machines, Provision};
use std::process::{Command, Output};
use std::sync::Mutex;

struct Fake {
    home: PathBuf,
    calls: Mutex<Vec<(PathBuf, Vec<String>)>>,
    /// A clone that dies part way, as one the core's limit ends would: it leaves a folder.
    broken_clone: Mutex<bool>,
}

impl Machines for Fake {
    fn exec(
        &self,
        _machine: &str,
        cwd: &Path,
        argv: &[String],
        _limit: Duration,
    ) -> Result<Output, String> {
        self.calls
            .lock()
            .unwrap()
            .push((cwd.to_owned(), argv.to_vec()));
        if argv.get(1).map(String::as_str) == Some("clone") && *self.broken_clone.lock().unwrap() {
            let target = PathBuf::from(argv.last().unwrap());
            std::fs::create_dir_all(target.join(".git")).unwrap();
            return Err("core_closed: the Machine's core went away".into());
        }
        Command::new(&argv[0])
            .args(&argv[1..])
            .current_dir(cwd)
            .env("HOME", &self.home)
            .output()
            .map_err(|err| err.to_string())
    }

    fn read_file(&self, _machine: &str, path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn write_file(&self, _machine: &str, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, bytes)
    }
}

impl Fake {
    fn argvs(&self) -> Vec<Vec<String>> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .map(|(_, argv)| argv.clone())
            .collect()
    }
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

/// A Project folder on this Mac (`h`) cloned from a bare `origin`, its runner, and Machine `m`.
struct Two {
    _dir: tempfile::TempDir,
    project: PathBuf,
    h: Git,
    fake: Arc<Fake>,
}

fn two() -> Two {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let origin = root.join("origin.git");
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    let project = root.join("h").join("proj");
    std::fs::create_dir_all(&project).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    std::fs::write(project.join("a.txt"), "a\n").unwrap();
    git(&project, &["add", "."]);
    git(&project, &["commit", "-q", "-m", "one"]);
    git(
        &project,
        &["remote", "add", "origin", &origin.to_string_lossy()],
    );
    git(&project, &["push", "-q", "origin", "main"]);
    let home = root.join("m-home");
    std::fs::create_dir_all(&home).unwrap();
    let fake = Arc::new(Fake {
        home,
        calls: Mutex::default(),
        broken_clone: Mutex::new(false),
    });
    let h = Git::from_env();
    h.set_host(Arc::clone(&fake) as Arc<dyn Machines>);
    Two {
        _dir: dir,
        project,
        h,
        fake,
    }
}

impl Two {
    fn plan(&self, id: &str) -> Result<Provision, rpc::RpcError> {
        self.h
            .plan_in_clone(&self.project, Some("m".into()), id, None)
    }

    fn clone_path(&self) -> PathBuf {
        let location = self.plan("probe").unwrap().worktree.location.unwrap();
        PathBuf::from(location.repo)
    }
}

#[test]
fn mc88_first_start_clones_then_fetches() {
    let t = two();
    let first = t.plan("1").unwrap();
    let clone = first.worktree.location.clone().unwrap();
    assert_eq!(clone.machine.as_deref(), Some("m"));
    assert!(
        clone
            .repo
            .starts_with(&*t.fake.home.join(".roundup/clones").to_string_lossy())
    );
    let clones = |argvs: &[Vec<String>]| argvs.iter().filter(|a| a[1] == "clone").count();
    let argvs = t.fake.argvs();
    assert_eq!(clones(&argvs), 1, "{argvs:?}");
    assert!(argvs.iter().any(|a| a[1] == "clone" && a[3] == clone.repo));
    let before = argvs.len();
    t.plan("2").unwrap();
    let later = t.fake.argvs()[before..].to_vec();
    assert_eq!(clones(&later), 0, "{later:?}");
    assert!(
        later.iter().any(|a| a[1..] == ["fetch", "origin"]),
        "{later:?}"
    );
}

#[test]
fn mc88_worktree_is_made_in_the_clone() {
    let t = two();
    let plan = t.plan("1").unwrap();
    let (git, repo) = t.h.at(plan.worktree.location.as_ref(), &t.project);
    assert_eq!(
        repo,
        PathBuf::from(&plan.worktree.location.as_ref().unwrap().repo)
    );
    let made = git.provision(&repo, &plan).unwrap();
    assert!(made.path.starts_with(&repo), "{}", made.path.display());
    let calls = t.fake.calls.lock().unwrap().clone();
    assert!(
        calls
            .iter()
            .any(|(cwd, argv)| *cwd == repo && argv[1..3] == ["worktree", "add"])
    );
    let tip = |dir: &Path| self::git(dir, &["rev-parse", "HEAD"]);
    assert_eq!(tip(&made.path), tip(&t.project));
    assert_eq!(made.base, "main");
}

#[test]
fn mc88_missing_base_fails_coded() {
    let t = two();
    std::fs::write(t.project.join("b.txt"), "b\n").unwrap();
    git(&t.project, &["add", "."]);
    git(&t.project, &["commit", "-q", "-m", "unpushed"]);
    let head = git(&t.project, &["rev-parse", "HEAD"]);
    let err = t.plan("1").unwrap_err();
    assert!(
        err.message.starts_with("base_not_on_origin"),
        "{}",
        err.message
    );
    assert!(err.message.contains(&head), "{}", err.message);
}

#[test]
fn mc88_no_origin_fails_coded() {
    let t = two();
    git(&t.project, &["remote", "remove", "origin"]);
    let err = t.plan("1").unwrap_err();
    assert!(err.message.starts_with("no_origin"), "{}", err.message);
    assert!(t.fake.argvs().iter().all(|a| a[1] != "clone"));
}

#[test]
fn mc88_failed_clone_leaves_no_folder() {
    let t = two();
    let clone = t.clone_path();
    std::fs::remove_dir_all(&clone).unwrap();
    *t.fake.broken_clone.lock().unwrap() = true;
    assert!(t.plan("1").is_err());
    assert!(!clone.exists());
    *t.fake.broken_clone.lock().unwrap() = false;
    let before = t.fake.argvs().len();
    t.plan("2").unwrap();
    assert!(t.fake.argvs()[before..].iter().any(|a| a[1] == "clone"));
}

#[test]
fn mc88_land_from_clone_fails_coded() {
    let t = two();
    let plan = t.plan("1").unwrap();
    let (git, repo) = t.h.at(plan.worktree.location.as_ref(), &t.project);
    let made = git.provision(&repo, &plan).unwrap();
    git.finish(&repo, &plan).unwrap();
    let base = self::git(&t.project, &["rev-parse", "main"]);
    let err = git.land(&repo, &made, Some("true")).unwrap_err();
    assert!(
        err.message.starts_with("land_from_clone"),
        "{}",
        err.message
    );
    assert_eq!(self::git(&t.project, &["rev-parse", "main"]), base);
}
