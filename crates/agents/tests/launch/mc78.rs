use super::*;
use agents::claude_code::{Folders, Request};
use agents::worktree::Machines;
use std::collections::BTreeMap;
use std::os::unix::process::ExitStatusExt;
use std::process::Output;
use std::sync::Mutex;

const CLAUDE: &str = "/home/m/.local/bin/claude";
pub(super) const PROJECT: &str = "/srv/m/proj";

#[derive(Default)]
pub(super) struct Core {
    folders: Vec<String>,
    pub(super) files: Mutex<BTreeMap<PathBuf, String>>,
    execs: Mutex<Vec<Vec<String>>>,
    writes: Mutex<Vec<PathBuf>>,
}

impl Core {
    pub(super) fn on_m(folders: &[&str]) -> Arc<Self> {
        Arc::new(Self {
            folders: folders.iter().map(|f| (*f).to_owned()).collect(),
            ..Self::default()
        })
    }

    fn has(&self, path: &str, text: &str) {
        self.files.lock().unwrap().insert(path.into(), text.into());
    }

    pub(super) fn launch(
        &self,
        this: &Arc<Self>,
        s: &Setup,
        cwd: &Path,
    ) -> Result<Vec<String>, rpc::RpcError> {
        self.launch_as(this, s, cwd, Role::Agent)
    }

    fn launch_as(
        &self,
        this: &Arc<Self>,
        s: &Setup,
        cwd: &Path,
        role: Role,
    ) -> Result<Vec<String>, rpc::RpcError> {
        let launcher = s
            .launcher()
            .on_machine(Some("m"), Arc::clone(this), Some("m"));
        launcher.prepare_on(&Request {
            folders: Folders {
                project: Path::new(PROJECT),
                data: &s.dir,
                adopted: None,
            },
            id: "7",
            attempt: "1",
            cwd,
            resume: None,
            role,
            facts: &Default::default(),
        })
    }
}

fn out(code: i32, stdout: &str) -> Output {
    Output {
        status: std::process::ExitStatus::from_raw(code << 8),
        stdout: stdout.as_bytes().to_vec(),
        stderr: Vec::new(),
    }
}

impl Machines for Core {
    fn exec(
        &self,
        _machine: &str,
        _cwd: &Path,
        argv: &[String],
        _limit: std::time::Duration,
    ) -> Result<Output, String> {
        self.execs.lock().unwrap().push(argv.to_vec());
        let [_, _, script, _, args @ ..] = argv else {
            return Ok(out(0, ""));
        };
        Ok(match (script.as_str(), args) {
            ("cd \"$1\" && pwd -P", [dir]) if dir == PROJECT || self.folders.contains(dir) => {
                out(0, dir)
            }
            ("cd \"$1\" && pwd -P", _) => out(1, ""),
            ("printf %s \"$HOME\"", _) => out(0, "/home/m"),
            ("printf %s \"$PATH\"", _) => out(0, "/home/m/.local/bin:/usr/bin"),
            ("command -v \"$1\"", _) => out(0, CLAUDE),
            ("test -L \"$1\"", _) => out(1, ""),
            _ => out(0, ""),
        })
    }

    fn read_file(&self, _machine: &str, path: &Path) -> std::io::Result<String> {
        self.files
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| std::io::ErrorKind::NotFound.into())
    }

    fn write_file(&self, _machine: &str, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
        self.writes.lock().unwrap().push(path.to_owned());
        self.files
            .lock()
            .unwrap()
            .insert(path.to_owned(), String::from_utf8_lossy(bytes).into_owned());
        Ok(())
    }
}

#[test]
fn mc78_a_remote_cwd_is_checked_on_its_machine() {
    let s = setup();
    let core = Core::on_m(&["/srv/m/proj/work"]);
    let err = core.launch(&core, &s, &s.cwd).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("Machine m"), "{}", err.message);
    assert!(err.message.contains(&s.cwd.to_string_lossy().into_owned()));
    assert!(
        core.launch(&core, &s, Path::new("/srv/m/proj/work"))
            .is_ok()
    );
}

#[test]
fn mc78_a_remote_argv_names_no_path_of_this_mac() {
    let s = setup();
    let core = Core::on_m(&["/srv/m/proj/work"]);
    let argv = core
        .launch(&core, &s, Path::new("/srv/m/proj/work"))
        .unwrap();
    assert_eq!(argv[0], CLAUDE);
    let mac = s.root.path().to_string_lossy().into_owned();
    assert!(argv.iter().all(|word| !word.starts_with(&mac)), "{argv:?}");
    assert!(!s.dir.join("agents").exists());
}

#[test]
fn mc78_remote_launch_files_are_written_by_file_methods() {
    let s = setup();
    let core = Core::on_m(&["/srv/m/proj/work"]);
    let argv = core
        .launch(&core, &s, Path::new("/srv/m/proj/work"))
        .unwrap();
    let writes = core.writes.lock().unwrap().clone();
    for path in [&argv[2], &argv[4]] {
        assert!(
            writes.contains(&PathBuf::from(path)),
            "{path} in {writes:?}"
        );
    }
    assert!(
        core.files
            .lock()
            .unwrap()
            .contains_key(Path::new("/home/m/.claude.json"))
    );
    for exec in core.execs.lock().unwrap().iter() {
        assert!(!matches!(exec[0].as_str(), "cat" | "tee"), "{exec:?}");
        assert!(!exec.iter().any(|word| word.contains('>')), "{exec:?}");
    }
}

#[test]
fn mc78_remote_user_settings_come_from_the_machine() {
    let s = setup();
    let core = Core::on_m(&["/srv/m/proj/work"]);
    std::fs::write(
        s.root.path().join("settings.json"),
        r#"{"outputStyle":"Mac"}"#,
    )
    .unwrap();
    let argv = core
        .launch(&core, &s, Path::new("/srv/m/proj/work"))
        .unwrap();
    let held = |core: &Core, argv: &[String]| {
        let text = core.files.lock().unwrap()[Path::new(&argv[2])].clone();
        serde_json::from_str::<Value>(&text).unwrap()["outputStyle"].clone()
    };
    assert_eq!(held(&core, &argv), "hold:Plain");
    core.has(
        "/home/m/.claude/settings.json",
        r#"{"outputStyle":"Remote"}"#,
    );
    let argv = core
        .launch(&core, &s, Path::new("/srv/m/proj/work"))
        .unwrap();
    assert_eq!(held(&core, &argv), Value::Null);
}

#[test]
fn mc78_a_local_launch_is_unchanged() {
    let s = setup();
    let core = Core::on_m(&[]);
    let _remote = s
        .launcher()
        .on_machine(Some("m"), Arc::clone(&core), Some("m"));
    let argv = s.prepare("7").unwrap();
    assert_eq!(argv[0], "fake-claude");
    assert!(Path::new(&argv[2]).starts_with(s.dir.canonicalize().unwrap()));
    assert!(Path::new(&argv[2]).is_file());
    assert!(core.execs.lock().unwrap().is_empty());
    assert!(core.writes.lock().unwrap().is_empty());
}

const WORK: &str = "/srv/m/proj/work";

fn door(core: &Arc<Core>, s: &Setup) -> Vec<String> {
    core.launch_as(core, s, Path::new(WORK), Role::Door)
        .unwrap()
}

fn plugin_dirs(argv: &[String]) -> Vec<&String> {
    argv.windows(2)
        .filter(|pair| pair[0] == "--plugin-dir")
        .map(|pair| &pair[1])
        .collect()
}

#[test]
fn mc80_a_remote_door_has_the_bundled_skill() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    let argv = door(&core, &s);
    let settings = core.files.lock().unwrap()[Path::new(&argv[2])].clone();
    assert!(!settings.contains("statusLine"), "{settings}");
    let hope = plugin_dirs(&argv)
        .into_iter()
        .find(|dir| dir.ends_with("/hope"))
        .expect("hope is named");
    assert!(
        core.files
            .lock()
            .unwrap()
            .contains_key(&Path::new(hope).join("skills/intent/SKILL.md"))
    );
}

#[test]
fn mc80_bundled_plugins_are_written_by_file_methods() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    let argv = door(&core, &s);
    let writes = core.writes.lock().unwrap().clone();
    let dirs = plugin_dirs(&argv);
    assert!(dirs.len() >= 3, "{argv:?}");
    let mac = s.root.path().to_string_lossy().into_owned();
    for dir in dirs {
        assert!(!dir.starts_with(&mac), "{dir}");
        assert!(
            writes.iter().any(|path| path.starts_with(dir)),
            "{dir} in {writes:?}"
        );
    }
    for exec in core.execs.lock().unwrap().iter() {
        assert!(!matches!(exec[0].as_str(), "cat" | "tee"), "{exec:?}");
        assert!(!exec.iter().any(|word| word.contains('>')), "{exec:?}");
    }
}

#[test]
fn mc80_a_remote_plugin_folder_that_is_a_symlink_is_refused() {
    struct Linked(Arc<Core>);
    impl Machines for Linked {
        fn exec(
            &self,
            machine: &str,
            cwd: &Path,
            argv: &[String],
            limit: std::time::Duration,
        ) -> Result<Output, String> {
            if let [_, _, script, _, path] = argv
                && script == "test -L \"$1\""
                && path.ends_with(".plugins")
            {
                return Ok(out(0, ""));
            }
            self.0.exec(machine, cwd, argv, limit)
        }
        fn read_file(&self, machine: &str, path: &Path) -> std::io::Result<String> {
            self.0.read_file(machine, path)
        }
        fn write_file(&self, machine: &str, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            self.0.write_file(machine, path, bytes)
        }
    }
    let s = setup();
    let core = Core::on_m(&[WORK]);
    let launcher =
        s.launcher()
            .on_machine(Some("m"), Arc::new(Linked(Arc::clone(&core))), Some("m"));
    let err = launcher
        .prepare_on(&Request {
            folders: Folders {
                project: Path::new(PROJECT),
                data: &s.dir,
                adopted: None,
            },
            id: "7",
            attempt: "1",
            cwd: Path::new(WORK),
            resume: None,
            role: Role::Door,
            facts: &Default::default(),
        })
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(err.message.contains("symlink"), "{}", err.message);
    assert!(
        !core
            .writes
            .lock()
            .unwrap()
            .iter()
            .any(|path| path.to_string_lossy().contains(".plugins/"))
    );
}

#[test]
fn mc80_a_local_door_is_unchanged() {
    let s = setup();
    let core = Core::on_m(&[]);
    let _remote = s
        .launcher()
        .on_machine(Some("m"), Arc::clone(&core), Some("m"));
    let argv = s.prepare_as("7", Role::Door).unwrap();
    assert!(Path::new(&argv[2]).is_file());
    assert!(
        plugin_dirs(&argv)
            .iter()
            .all(|dir| !dir.contains(".plugins"))
    );
    assert!(core.execs.lock().unwrap().is_empty());
    assert!(core.writes.lock().unwrap().is_empty());
}

fn remote_hope(core: &Core, with_skill: bool) {
    remote_hope_listed(
        core,
        with_skill,
        r#"{"plugins":{"hope@mk":[{"installPath":"/home/m/hope"}]}}"#,
    );
}

fn remote_hope_listed(core: &Core, with_skill: bool, installed: &str) {
    core.has(
        "/home/m/.claude/settings.json",
        r#"{"enabledPlugins":{"hope@mk":true}}"#,
    );
    core.has("/home/m/.claude/plugins/installed_plugins.json", installed);
    if with_skill {
        core.has("/home/m/hope/skills/intent/SKILL.md", "REMOTE INTENT");
    }
}

fn marked_missing(core: &Core, argv: &[String]) -> bool {
    core.files.lock().unwrap()[Path::new(&argv[2])].contains("statusLine")
}

#[test]
fn mc81_a_remote_door_with_the_users_hope_has_the_skill() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    remote_hope(&core, true);
    let argv = door(&core, &s);
    assert!(!marked_missing(&core, &argv));
    assert!(
        !plugin_dirs(&argv).iter().any(|dir| dir.ends_with("/hope")),
        "the bundled hope is not delivered: {argv:?}"
    );
}

#[test]
fn mc81_a_remote_users_hope_without_the_skill_is_marked_missing() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    remote_hope(&core, false);
    let argv = door(&core, &s);
    assert!(marked_missing(&core, &argv));
}

#[test]
fn mc81_the_remote_intent_check_reads_no_file_of_this_mac() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    remote_hope(&core, false);
    let mac = s.root.path().join("hope");
    std::fs::create_dir_all(mac.join("skills/intent")).unwrap();
    std::fs::write(mac.join("skills/intent/SKILL.md"), "MAC").unwrap();
    std::fs::create_dir_all(s.root.path().join("plugins")).unwrap();
    std::fs::write(
        s.root.path().join("plugins/installed_plugins.json"),
        format!(
            r#"{{"plugins":{{"hope@mk":[{{"installPath":"{}"}}]}}}}"#,
            mac.display()
        ),
    )
    .unwrap();
    let argv = door(&core, &s);
    assert!(marked_missing(&core, &argv));
}

const V1: &str = r#"{"plugins":{"hope@mk":{"installPath":"/home/m/hope"}}}"#;

#[test]
fn mc82_a_version_1_plugin_list_with_the_skill_has_it() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    remote_hope_listed(&core, true, V1);
    let argv = door(&core, &s);
    assert!(!marked_missing(&core, &argv));
}

#[test]
fn mc82_a_version_1_plugin_list_without_the_skill_is_marked_missing() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    remote_hope_listed(&core, false, V1);
    let argv = door(&core, &s);
    assert!(marked_missing(&core, &argv));
}

#[test]
fn mc82_a_list_of_installs_still_reads_its_first_entry() {
    let s = setup();
    let core = Core::on_m(&[WORK]);
    remote_hope_listed(
        &core,
        true,
        r#"{"plugins":{"hope@mk":[{"installPath":"/home/m/hope"},{"installPath":"/home/m/other"}]}}"#,
    );
    let argv = door(&core, &s);
    assert!(!marked_missing(&core, &argv));
}

fn launched_on_m(s: &Setup, core: &Arc<Core>) -> agents::claude_code::Launcher {
    let launcher = s
        .launcher()
        .on_machine(Some("m"), Arc::clone(core), Some("m"));
    launcher
        .prepare_on(&Request {
            folders: Folders {
                project: Path::new(PROJECT),
                data: &s.dir,
                adopted: None,
            },
            id: "7",
            attempt: "1",
            cwd: Path::new(PROJECT),
            resume: None,
            role: Role::Agent,
            facts: &Default::default(),
        })
        .unwrap();
    launcher
}

#[test]
fn mc84_a_restarted_daemon_writes_a_note_to_the_machines_inbox_socket() {
    let s = setup();
    let core = Core::on_m(&[PROJECT]);
    let launcher = launched_on_m(&s, &core);
    let socket = launcher.socket_path("7").unwrap();
    assert!(socket.starts_with(PROJECT), "{}", socket.display());
    assert!(socket.ends_with("run/7.sock"));
}

#[test]
fn mc84_an_unverified_saved_socket_leaves_the_note_pending() {
    let s = setup();
    let core = Core::on_m(&[PROJECT]);
    let launcher = launched_on_m(&s, &core);
    assert!(matches!(
        launcher.inbox_check("7"),
        contracts::agent::Inbox::Missing
    ));
    assert!(launcher.inbox_write("7", &[], false).is_err());
    assert!(
        !launcher
            .socket_path("7")
            .unwrap()
            .starts_with(s.dir.canonicalize().unwrap())
    );
}

#[test]
fn mc84_a_local_agent_restarts_unchanged() {
    let s = setup();
    let launcher = s.launcher();
    s.prepare("7").unwrap();
    assert_eq!(
        launcher.socket_path("7").unwrap().file_name().unwrap(),
        "7.sock"
    );
    assert!(!launcher.socket_path("7").unwrap().starts_with(PROJECT));
}
