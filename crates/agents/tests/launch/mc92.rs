use super::mc78::Core;
use super::*;
use agents::claude_code::{Folders, Request};

const MAC: &str = "/Users/a/p";

fn launch(core: &Arc<Core>, s: &Setup, folder: Option<&str>) -> Result<Vec<String>, rpc::RpcError> {
    s.launcher()
        .on_machine(Some("m"), Arc::clone(core))
        .folder_on(folder)
        .prepare_on(&Request {
            folders: Folders {
                project: Path::new(MAC),
                data: &s.dir,
                adopted: None,
            },
            id: "7",
            attempt: "1",
            cwd: Path::new("/home/m/work"),
            resume: None,
            role: Role::Agent,
            facts: &Default::default(),
        })
}

fn clone_root(s: &Setup) -> String {
    let err = launch(&Core::on_m(&["/home/m/work"]), s, None).unwrap_err();
    err.message
        .split_whitespace()
        .find(|word| word.starts_with("/home/m/.roundup/clones/"))
        .unwrap()
        .to_owned()
}

#[test]
fn mc92_launch_files_sit_under_the_machines_folder() {
    let s = setup();
    let root = clone_root(&s);
    let core = Core::on_m(&["/home/m/work", &root]);
    let argv = launch(&core, &s, None).unwrap();
    let prefix = format!("{root}/.roundup/agents/");
    let files = core.files.lock().unwrap();
    let launch_files: Vec<_> = files
        .keys()
        .filter(|path| path.to_string_lossy().contains("/.roundup/agents/"))
        .collect();
    assert!(!launch_files.is_empty());
    assert!(
        launch_files.iter().all(|path| path.starts_with(&prefix)),
        "{files:?}"
    );
    assert!(!argv.iter().any(|arg| arg.contains(MAC)), "{argv:?}");
    assert!(argv.iter().any(|arg| arg.starts_with(&prefix)), "{argv:?}");
}

#[test]
fn mc92_a_folder_on_the_machine_is_used_as_it_is() {
    let s = setup();
    let core = Core::on_m(&["/home/m/work", MAC]);
    launch(&core, &s, Some("m")).unwrap();
    let files = core.files.lock().unwrap();
    assert!(files.contains_key(Path::new("/Users/a/p/.roundup/agents/7.settings.json")));
}

#[test]
fn mc92_a_missing_machine_root_fails_coded() {
    let s = setup();
    let core = Core::on_m(&["/home/m/work"]);
    let err = launch(&core, &s, None).unwrap_err();
    assert_eq!(err.code, rpc::code::INVALID_PARAMS);
    assert!(err.message.contains("Machine m"), "{}", err.message);
    assert!(
        err.message.contains("/home/m/.roundup/clones/"),
        "{}",
        err.message
    );
    assert!(core.files.lock().unwrap().is_empty());
}
