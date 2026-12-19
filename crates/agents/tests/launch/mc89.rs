use super::*;
use agents::claude_code::{Folders, Request};
use agents::machine_move::{Conversation, carry};
use agents::worktree::{Git, Machines, Worktree};
use std::os::unix::fs::PermissionsExt;
use std::process::{Command, Output};
use std::sync::Mutex;

const SESSION: &str = "11111111-1111-4111-8111-111111111111";
const RECORDS: &str = "{\"type\":\"user\"}\n";

pub(super) struct Core {
    pub(super) root: PathBuf,
    pub(super) calls: Mutex<Vec<(String, PathBuf, Vec<String>)>>,
    pub(super) writes: Mutex<Vec<(String, PathBuf)>>,
    pub(super) refuse_writes: Mutex<bool>,
}

impl Core {
    fn home(&self, machine: &str) -> PathBuf {
        self.root.join(format!("{machine}-home"))
    }

    fn argvs_on(&self, machine: &str) -> Vec<(PathBuf, Vec<String>)> {
        let calls = self.calls.lock().unwrap();
        calls
            .iter()
            .filter(|(on, _, _)| on == machine)
            .map(|(_, cwd, argv)| (cwd.clone(), argv.clone()))
            .collect()
    }
}

impl Machines for Core {
    fn exec(
        &self,
        machine: &str,
        cwd: &Path,
        argv: &[String],
        _limit: Duration,
    ) -> Result<Output, String> {
        self.calls
            .lock()
            .unwrap()
            .push((machine.to_owned(), cwd.to_owned(), argv.to_vec()));
        Command::new(&argv[0])
            .args(&argv[1..])
            .current_dir(cwd)
            .env("HOME", self.home(machine))
            .output()
            .map_err(|err| err.to_string())
    }

    fn read_file(&self, _machine: &str, path: &Path) -> std::io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn write_file(&self, machine: &str, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        if *self.refuse_writes.lock().unwrap() && path.extension().is_some_and(|e| e == "jsonl") {
            return Err(std::io::Error::other("core_closed: the Machine went away"));
        }
        self.writes
            .lock()
            .unwrap()
            .push((machine.to_owned(), path.to_owned()));
        std::fs::create_dir_all(path.parent().unwrap())?;
        std::fs::write(path, bytes)
    }
}

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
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

pub(super) struct OnA {
    pub(super) _dir: tempfile::TempDir,
    pub(super) root: PathBuf,
    pub(super) project: PathBuf,
    pub(super) git: Git,
    pub(super) core: Arc<Core>,
    pub(super) launcher: Launcher,
    pub(super) worktree: Worktree,
}

fn bucket_sidecar(root: &Path) -> PathBuf {
    let dir = root.join("sidecar");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("list.mjs"), "").unwrap();
    let node = dir.join("node");
    std::fs::write(
        &node,
        "#!/bin/sh\nwhile IFS= read -r line; do\n  b=$(printf '%s' \"$line\" | sed -n 's/.*\"dir\":\"\\([^\"]*\\)\".*/\\1/p' | sed 's/[^A-Za-z0-9]/-/g')\n  printf '{\"sdk\":\"fake\",\"path\":\"%s\"}\\n' \"$b\"\ndone\n",
    )
    .unwrap();
    std::fs::set_permissions(&node, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir
}

pub(super) fn on_a() -> OnA {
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
    let core = Arc::new(Core {
        root: root.clone(),
        calls: Mutex::default(),
        writes: Mutex::default(),
        refuse_writes: Mutex::new(false),
    });
    for machine in ["a", "b"] {
        let home = core.home(machine);
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join(".gitconfig"),
            "[user]\n\tname = t\n\temail = t@t\n[commit]\n\tgpgsign = false\n",
        )
        .unwrap();
    }
    let g = Git::from_env();
    g.set_host(Arc::clone(&core) as Arc<dyn Machines>);
    let plan = g
        .plan_in_clone(&project, Some("a".into()), "7", None)
        .unwrap();
    let (at_a, repo) = g.at(plan.worktree.location.as_ref(), &project);
    git(Path::new(&repo), &["config", "user.name", "t"]);
    git(Path::new(&repo), &["config", "user.email", "t@t"]);
    let worktree = at_a.provision(&repo, &plan).unwrap();
    at_a.finish(&repo, &plan).unwrap();
    std::fs::write(worktree.path.join("wip.txt"), "unsaved\n").unwrap();
    let launcher = Launcher::new(
        "/bin/echo",
        root.join("claude.json"),
        root.join("rup"),
        None,
    )
    .with_sidecar(bucket_sidecar(&root));
    let transcript = launcher
        .transcript_under(&core.home("a"), &worktree.path, SESSION)
        .unwrap();
    std::fs::create_dir_all(transcript.parent().unwrap()).unwrap();
    std::fs::write(&transcript, RECORDS).unwrap();
    OnA {
        _dir: dir,
        root,
        project,
        git: g,
        core,
        launcher,
        worktree,
    }
}

impl OnA {
    pub(super) fn move_to_b(&self) -> Result<agents::machine_move::Carried, rpc::RpcError> {
        carry(
            &self.git,
            &self.launcher,
            &self.project,
            "7",
            (Some("a".into()), &self.worktree),
            &Conversation {
                session: SESSION,
                cwd: &self.worktree.path,
            },
            Some("b".into()),
        )
    }
}

#[test]
fn mc89_move_carries_branch_and_conversation() {
    let t = on_a();
    let carried = t.move_to_b().unwrap();
    let pushed = t
        .core
        .argvs_on("a")
        .into_iter()
        .any(|(_, argv)| argv[0] == "git" && argv[1] == "push");
    assert!(pushed);
    let origin = t.root.join("origin.git");
    let branch = &t.worktree.branch;
    assert_eq!(
        git(&origin, &["log", "-1", "--format=%s", branch]),
        "Move to b"
    );
    let clone = carried.worktree.location.clone().unwrap();
    assert_eq!(clone.machine.as_deref(), Some("b"));
    assert!(t.core.argvs_on("b").iter().any(|(cwd, argv)| {
        cwd.as_path() == Path::new(&clone.repo) && argv[1..3] == ["worktree", "add"]
    }));
    assert!(carried.worktree.path.starts_with(t.core.home("b")));
    assert_eq!(
        std::fs::read_to_string(carried.worktree.path.join("wip.txt")).unwrap(),
        "unsaved\n"
    );
    let at_b = t
        .launcher
        .transcript_under(&t.core.home("b"), &carried.cwd, SESSION)
        .unwrap();
    let writes = t.core.writes.lock().unwrap().clone();
    assert!(
        writes.contains(&("b".to_owned(), at_b.clone())),
        "{at_b:?} {writes:?}"
    );
    assert_eq!(std::fs::read_to_string(&at_b).unwrap(), RECORDS);
    let data = t.root.join("data");
    std::fs::create_dir_all(&data).unwrap();
    let argv = t
        .launcher
        .on_machine(Some("b"), Arc::clone(&t.core), Some("b"))
        .prepare_on(&Request {
            folders: Folders {
                project: &t.project,
                data: &data,
                adopted: None,
            },
            id: "7",
            attempt: "1",
            cwd: &carried.cwd,
            resume: Some(SESSION),
            role: Role::Agent,
            facts: &Default::default(),
        })
        .unwrap();
    assert!(
        argv.windows(2).any(|pair| pair == ["--resume", SESSION]),
        "{argv:?}"
    );
}

#[test]
fn mc89_failed_move_leaves_the_agent_on_a() {
    let t = on_a();
    *t.core.refuse_writes.lock().unwrap() = true;
    assert!(t.move_to_b().is_err());
    assert!(t.worktree.path.join("wip.txt").is_file());
    let clones = t.core.home("b").join(".roundup").join("clones");
    let clone = std::fs::read_dir(&clones)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        git(&clone, &["worktree", "list", "--porcelain"])
            .lines()
            .filter(|line| line.starts_with("worktree "))
            .count(),
        1
    );
    assert_eq!(git(&clone, &["branch", "--list", &t.worktree.branch]), "");
    let transcripts = t.core.writes.lock().unwrap().clone();
    assert!(
        transcripts
            .iter()
            .all(|(_, path)| path.extension().is_none_or(|e| e != "jsonl"))
    );
}
