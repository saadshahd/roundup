use std::sync::{Arc, Mutex};

use super::provisioning::spawn_on;
use crate::common::{fake_claude, init_repo};
use agents::Agents;
use agents::RunsSetup;
use agents::claude_code::Launcher;
use rpc::Bus;
use terminal::Terminals;

use super::*;

pub(super) type Log = Arc<Mutex<Vec<(PathBuf, String)>>>;

struct Setup {
    log: Log,
    fails: Option<(&'static str, i32)>,
}

#[async_trait::async_trait]
impl RunsSetup for Setup {
    async fn run(&self, dir: &Path, command: &str) -> i32 {
        self.log
            .lock()
            .unwrap()
            .push((dir.to_owned(), command.to_owned()));
        if command == "install" {
            std::fs::write(dir.join("installed"), "").unwrap();
        }
        match self.fails {
            Some((failing, code)) if failing == command => code,
            _ => 0,
        }
    }
}

pub(super) fn kept(spare_json: Option<&str>, fails: Option<(&'static str, i32)>) -> (Fixture, Log) {
    kept_over(Git::from_env(), spare_json, fails)
}

pub(super) fn kept_with(git: Git, spare_json: Option<&str>) -> Fixture {
    kept_over(git, spare_json, None).0
}

fn kept_over(
    git: Git,
    spare_json: Option<&str>,
    fails: Option<(&'static str, i32)>,
) -> (Fixture, Log) {
    let f = Fixture::in_git_project("sleep 30", git);
    let file = f.dir.path().join(".roundup/spare.json");
    match spare_json {
        Some(json) => std::fs::write(file, json).unwrap(),
        None => std::fs::remove_file(file).unwrap(),
    }
    let log = Log::default();
    let setup = Setup {
        log: log.clone(),
        fails,
    };
    let Fixture {
        dir,
        bus,
        events,
        agents,
        terminals,
    } = f;
    let agents = agents.with_spare_runner(setup);
    (
        Fixture {
            dir,
            bus,
            events,
            agents,
            terminals,
        },
        log,
    )
}

const TWO: &str = r#"{"count": 2, "prepare": ["install", "build"],
    "refresh": [{"run": "reinstall", "when": "lock.txt-changed"},
                {"run": "rebuild", "when": "other.txt-changed"}]}"#;

pub(super) fn ready(f: &Fixture) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(f.dir.path().join(".roundup/spares"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "ready"))
        .collect();
    found.sort();
    found
}

async fn until_ready(f: &Fixture, count: usize) {
    f.agents.keep_spares().await;
    assert_eq!(ready(f).len(), count, "ready spares: {:?}", ready(f));
}

fn commit_file(f: &Fixture, name: &str, text: &str) {
    std::fs::write(f.dir.path().join(name), text).unwrap();
    git_output(f.dir.path(), &["add", name]);
    git_output(f.dir.path(), &["commit", "-qm", name]);
}

fn ran(log: &Log, command: &str) -> usize {
    log.lock()
        .unwrap()
        .iter()
        .filter(|(_, ran)| ran == command)
        .count()
}

#[tokio::test]
async fn hu83_opening_prepares_count_spares() {
    let (f, log) = kept(Some(TWO), None);

    f.agents.keep_spares().await;

    assert_eq!(ready(&f).len(), 2);
    let log = log.lock().unwrap();
    let commands: Vec<_> = log.iter().map(|(_, command)| command.as_str()).collect();
    assert_eq!(commands, ["install", "build", "install", "build"]);
    assert_ne!(log[0].0, log[2].0);
}

#[tokio::test]
async fn hu83_a_failed_prepare_is_not_ready_and_is_named() {
    let (f, _) = kept(Some(TWO), Some(("build", 3)));
    let before = git_output(f.dir.path(), &["worktree", "list"]);

    f.agents.keep_spares().await;

    assert!(ready(&f).is_empty());
    let line = f.agents.spare_failure().expect("a failure line");
    assert!(line.contains("build") && line.contains('3'), "{line}");
    assert_eq!(git_output(f.dir.path(), &["worktree", "list"]), before);
}

#[tokio::test]
async fn hu83_spawn_takes_a_ready_spare_and_checks_out_the_branch() {
    let (f, log) = kept(Some(TWO), None);
    f.agents.keep_spares().await;
    let before = log.lock().unwrap().len();

    let node = spawn_on(&f, "step-1").await;

    let worktree = node.worktree().expect("a Worktree");
    let path = PathBuf::from(&worktree.path);
    assert!(path.join("installed").is_file(), "the prepared one");
    assert_eq!(
        git_output(&path, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "step-1"
    );
    assert!(
        log.lock().unwrap()[before..]
            .iter()
            .all(|(dir, _)| !dir.starts_with(&path)),
        "no prepare runs for the spawn"
    );
}

#[tokio::test]
async fn hu83_taking_a_spare_prepares_the_next() {
    let (f, log) = kept(Some(TWO), None);
    f.agents.keep_spares().await;

    spawn_on(&f, "step-1").await;

    until_ready(&f, 2).await;
    assert_eq!(ran(&log, "install"), 3);
}

#[tokio::test]
async fn hu83_spawn_with_no_ready_spare_falls_back_to_hu8() {
    let (f, log) = kept(Some(TWO), None);

    let node = spawn_on(&f, "step-1").await;

    let path = PathBuf::from(node.worktree().unwrap().path);
    assert!(path.is_dir());
    assert!(!path.join("installed").exists());
    assert_eq!(ran(&log, "install"), 0);
}

#[tokio::test]
async fn hu83_a_refused_branch_leaves_the_spare_idle() {
    let (f, _) = kept(Some(TWO), None);
    f.agents.keep_spares().await;
    let held = git_output(f.dir.path(), &["symbolic-ref", "--short", "HEAD"])
        .trim()
        .to_owned();
    let before = git_output(f.dir.path(), &["worktree", "list"]);
    let cwd = f.dir.path().to_string_lossy().into_owned();

    let err = f
        .call(
            "agent.spawn",
            json!({"cwd": cwd, "worktree": {"branch": held}}),
        )
        .await
        .unwrap_err();

    assert!(format!("{err:?}").contains(&held));
    assert_eq!(ready(&f).len(), 2);
    assert_eq!(git_output(f.dir.path(), &["worktree", "list"]), before);
}

#[tokio::test]
async fn hu83_a_changed_named_file_refreshes_idle_spares() {
    let (f, log) = kept(Some(TWO), None);
    f.agents.keep_spares().await;

    commit_file(&f, "lock.txt", "2");
    f.agents.keep_spares().await;
    f.agents.keep_spares().await;

    assert_eq!(ran(&log, "reinstall"), 2, "once per idle spare");
    assert_eq!(ran(&log, "rebuild"), 0);
}

#[tokio::test]
async fn hu83_a_taken_worktree_is_not_refreshed() {
    let (f, log) = kept(Some(TWO), None);
    f.agents.keep_spares().await;
    let node = spawn_on(&f, "step-1").await;
    let path = PathBuf::from(node.worktree().unwrap().path);
    until_ready(&f, 2).await;

    commit_file(&f, "lock.txt", "2");
    f.agents.keep_spares().await;

    let log = log.lock().unwrap();
    assert!(log.iter().any(|(_, command)| command == "reinstall"));
    assert!(
        log.iter()
            .filter(|(_, command)| command == "reinstall")
            .all(|(dir, _)| !dir.starts_with(&path))
    );
}

fn rooted(spare_json: Option<&str>) -> (Fixture, tempfile::TempDir) {
    let project = tempfile::tempdir().unwrap();
    init_repo(project.path());
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join("projects").join("p");
    std::fs::create_dir_all(&dir).unwrap();
    if let Some(json) = spare_json {
        std::fs::write(dir.join("spare.json"), json).unwrap();
    }
    let bin = fake_claude(project.path(), "sleep 30");
    let bus = Bus::new();
    let events = bus.subscribe();
    std::fs::write(dir.join("rup"), "").unwrap();
    let terminals = Arc::new(Terminals::open(&dir, bus.clone()).unwrap());
    let launcher = Launcher::new(&bin, dir.join("claude.json"), dir.join("rup"), None);
    let agents = Agents::open_in(
        project.path(),
        &dir,
        bus.clone(),
        Arc::clone(&terminals),
        launcher,
        Git::from_env(),
        agents::Quiet::default().shared(),
    )
    .unwrap()
    .with_channel_wait(false);
    let agents = agents
        .with_worktree_root(data.path().join("worktrees"))
        .with_spare_runner(Setup {
            log: Log::default(),
            fails: None,
        });
    (
        Fixture {
            dir: project,
            bus,
            events,
            agents,
            terminals,
        },
        data,
    )
}

fn spare_folders(data: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(data.join("worktrees"))
        .into_iter()
        .flatten()
        .flatten()
        .flat_map(|parent| std::fs::read_dir(parent.path()).unwrap())
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    found.sort();
    found
}

#[tokio::test]
async fn wl8847a_spares_fill_in_the_data_folder_beside_agent_folders() {
    let (f, data) = rooted(Some(r#"{"count": 2}"#));

    f.agents.keep_spares().await;

    let spares = spare_folders(data.path());
    assert_eq!(spares.len(), 2, "{spares:?}");
    let parent = spares[0].parent().unwrap().to_owned();
    for spare in &spares {
        assert_eq!(spare.parent().unwrap(), parent);
        assert!(
            spare
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("spare-")
        );
        assert!(!spare.starts_with(f.dir.path()));
        assert!(spare.with_extension("ready").is_file());
    }
    let node = spawn_on(&f, "step-1").await;
    assert_eq!(
        PathBuf::from(node.worktree().unwrap().path)
            .parent()
            .unwrap(),
        parent,
        "an Agent folder is in the same folder"
    );
}

#[tokio::test]
async fn wl8847a_a_spawn_keeps_the_spare_where_it_is() {
    let (f, data) = rooted(Some(r#"{"count": 1}"#));
    f.agents.keep_spares().await;
    let spares = spare_folders(data.path());
    assert_eq!(spares.len(), 1);
    let spare = spares[0].clone();

    let node = spawn_on(&f, "step-1").await;

    assert_eq!(PathBuf::from(node.worktree().unwrap().path), spare);
    let listed = git_output(f.dir.path(), &["worktree", "list"]);
    assert!(!listed.contains("agent-"), "nothing was moved: {listed}");
    assert_eq!(
        git_output(&spare, &["symbolic-ref", "--short", "HEAD"]).trim(),
        "step-1"
    );
    assert!(!spare.with_extension("ready").exists());
    until_ready_in(&f, &data, 1).await;
    let after = spare_folders(data.path());
    assert_eq!(after.len(), 2, "the pool filled again beside it: {after:?}");
    assert_eq!(after[0].parent(), after[1].parent());
    assert!(
        after.contains(&spare),
        "the Agent's folder is not removed by the fill"
    );
}

async fn until_ready_in(f: &Fixture, data: &tempfile::TempDir, count: usize) {
    f.agents.keep_spares().await;
    let ready = spare_folders(data.path())
        .iter()
        .filter(|path| path.with_extension("ready").is_file())
        .count();
    assert_eq!(ready, count, "{count} ready spares expected");
}

#[tokio::test]
async fn wl8847b_spare_settings_come_from_the_data_folder_not_the_project() {
    let (f, data) = rooted(None);
    let roundup = f.dir.path().join(".roundup");
    std::fs::create_dir_all(&roundup).unwrap();
    std::fs::write(roundup.join("spare.json"), r#"{"count": 2}"#).unwrap();
    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;
    assert_eq!(
        spare_folders(data.path()).len(),
        1,
        "the Project's file is ignored: only the default Spare"
    );

    std::fs::write(
        data.path().join("projects/p/spare.json"),
        r#"{"count": 2, "prepare": ["install"]}"#,
    )
    .unwrap();
    f.agents.keep_spares().await;

    let spares = spare_folders(data.path());
    assert_eq!(spares.len(), 2);
    assert!(spares.iter().any(|spare| spare.join("installed").is_file()));
    assert_eq!(
        std::fs::read_to_string(roundup.join("spare.json")).unwrap(),
        r#"{"count": 2}"#
    );
}

#[tokio::test]
async fn wl8847d_old_clean_spares_go_and_a_dirty_one_stays() {
    let (f, _data) = rooted(None);
    let project = f.dir.path();
    let old = project.join(".roundup/spares");
    std::fs::create_dir_all(&old).unwrap();
    for name in ["clean", "dirty"] {
        git_output(
            project,
            &[
                "worktree",
                "add",
                "--detach",
                old.join(name).to_str().unwrap(),
            ],
        );
        std::fs::write(old.join(format!("{name}.ready")), "x").unwrap();
    }
    std::fs::write(old.join("dirty/work.txt"), "mine").unwrap();

    f.agents.keep_spares().await;

    assert!(!old.join("clean").exists());
    assert!(!old.join("clean.ready").exists());
    assert_eq!(
        std::fs::read_to_string(old.join("dirty/work.txt")).unwrap(),
        "mine"
    );
    assert!(old.join("dirty.ready").exists());

    std::fs::remove_file(old.join("dirty/work.txt")).unwrap();
    f.agents.keep_spares().await;
    assert!(!old.join("dirty").exists());
    assert!(!project.join(".roundup").exists(), "emptied folders go");
}

#[tokio::test]
async fn wl8847d_a_spare_in_the_folder_still_in_use_is_not_an_old_one() {
    use std::os::unix::fs::MetadataExt as _;
    let (f, _log) = kept(Some(r#"{"count": 1}"#), None);
    f.agents.keep_spares().await;
    let folder = f.dir.path().join(".roundup/spares/spare-1");
    let made = std::fs::metadata(&folder).unwrap().ino();

    f.agents.keep_spares().await;

    assert_eq!(std::fs::metadata(&folder).unwrap().ino(), made);
}

fn spare_folder_count(f: &Fixture) -> usize {
    std::fs::read_dir(f.dir.path().join(".roundup/spares"))
        .into_iter()
        .flatten()
        .count()
}

#[tokio::test]
async fn g2e_open_with_worktrees_off_makes_no_spare() {
    let (f, log) = kept(None, None);

    f.agents.keep_spares().await;

    assert_eq!(spare_folder_count(&f), 0);
    assert!(log.lock().unwrap().is_empty());
    assert_eq!(
        git_output(f.dir.path(), &["worktree", "list"])
            .lines()
            .count(),
        1
    );
}

#[tokio::test]
async fn g2e_turning_worktrees_on_makes_the_default_spare() {
    let (f, _) = kept(None, None);
    f.agents.keep_spares().await;
    assert!(ready(&f).is_empty());

    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;

    assert_eq!(ready(&f).len(), 1);
}

#[tokio::test]
async fn g2e_turning_worktrees_off_stops_the_refill() {
    let (f, _) = kept(None, None);
    set_worktrees(&f, true, None).await;
    f.agents.keep_spares().await;
    let [spare] = ready(&f).try_into().unwrap();

    set_worktrees(&f, false, None).await;
    let folder = spare.with_extension("");
    std::fs::write(folder.join("work.txt"), "mine").unwrap();
    std::fs::remove_file(&spare).unwrap();
    f.agents.keep_spares().await;

    assert!(folder.exists(), "an existing Spare folder is left as it is");
    assert!(ready(&f).is_empty(), "no Spare is made or refilled");
    assert_eq!(spare_folder_count(&f), 1);
}
