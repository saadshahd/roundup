#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::disallowed_methods
)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Child;

use agents::{Role, claude_code::Launcher};
use rustix::process::{Pid, getpriority_process};

struct Run {
    root: tempfile::TempDir,
    data: PathBuf,
    out: PathBuf,
    agent: Child,
}

fn niceness(pid: u32) -> i32 {
    getpriority_process(Pid::from_raw(pid as i32)).unwrap()
}

fn script(path: &Path, body: &str) {
    std::fs::write(path, format!("#!/bin/sh\n{body}")).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn start(path_first: Option<&Path>, command_body: &str) -> Run {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("proj");
    let data = project.join(".roundup");
    let cwd = project.join("work");
    let out = root.path().join("out");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&cwd).unwrap();
    std::fs::create_dir_all(&out).unwrap();
    for name in ["ready", "done"] {
        std::process::Command::new("mkfifo")
            .arg(out.join(name))
            .status()
            .unwrap();
    }
    let rup = root.path().join("bin").join("rup");
    std::fs::create_dir_all(rup.parent().unwrap()).unwrap();
    std::fs::write(&rup, "").unwrap();
    let engine = root.path().join("engine");
    script(
        &out.join("run.sh"),
        &format!(
            "echo $$ > {o}/command\nsleep 60 &\necho $! > {o}/child\necho > {o}/ready\n{command_body}\nwait\n",
            o = out.display()
        ),
    );
    script(
        &engine,
        &format!(
            "sleep 60 &\necho $! > {o}/marked\n\"$CLAUDE_CODE_SHELL_PREFIX\" \"sh {o}/run.sh\"\necho $? > {o}/status\necho > {o}/done\nwait\n",
            o = out.display()
        ),
    );
    let launcher = Launcher::new(
        engine.to_str().unwrap(),
        root.path().join("claude.json"),
        rup,
        None,
    );
    let mut command = launcher
        .command_on(&agents::claude_code::Request {
            folders: agents::claude_code::Folders {
                project: &project,
                data: &data,
                adopted: None,
            },
            id: "7",
            attempt: "1",
            cwd: &cwd,
            resume: None,
            role: Role::Agent,
            facts: &Default::default(),
        })
        .unwrap();
    command.env("SHELL", "/bin/sh");
    if let Some(dir) = path_first {
        command.env("PATH", format!("{}:/usr/bin:/bin", dir.display()));
    }
    let agent = command.spawn().unwrap();
    std::fs::read_to_string(out.join("ready")).unwrap();
    Run {
        root,
        data,
        out,
        agent,
    }
}

impl Run {
    fn pid(&self, name: &str) -> u32 {
        std::fs::read_to_string(self.out.join(name))
            .unwrap()
            .trim()
            .parse()
            .unwrap()
    }

    fn stop(mut self) {
        for name in ["command", "child", "marked"] {
            if let Ok(text) = std::fs::read_to_string(self.out.join(name))
                && let Ok(pid) = text.trim().parse::<i32>()
            {
                let _ = std::process::Command::new("kill")
                    .arg(pid.to_string())
                    .status();
            }
        }
        let _ = self.agent.kill();
        let _ = self.agent.wait();
        drop(self.root);
    }
}

#[test]
fn lpc1_commands_and_children_run_below_the_agent() {
    let run = start(None, "");
    let (command, child, marked) = (run.pid("command"), run.pid("child"), run.pid("marked"));
    let agent = niceness(run.agent.id());
    assert!(niceness(command) > agent, "the command is lowered");
    assert!(niceness(child) > agent, "its child is lowered");
    assert_eq!(
        niceness(marked),
        agent,
        "a process that is no command keeps it"
    );
    run.stop();
}

#[test]
fn lpc2_agent_daemon_and_terminal_keep_their_priority() {
    let before = niceness(std::process::id());
    let run = start(None, "");
    assert_eq!(
        niceness(run.agent.id()),
        before,
        "the Agent keeps its value"
    );
    assert_eq!(niceness(run.pid("marked")), before);
    assert_eq!(
        niceness(std::process::id()),
        before,
        "the launcher's process keeps it"
    );
    run.stop();
}

#[test]
fn lpc4_a_refused_priority_still_runs_the_command_and_logs_once() {
    let stubs = tempfile::tempdir().unwrap();
    script(
        &stubs.path().join("nice"),
        "echo 'nice: cannot set niceness: Permission denied' >&2\nexit 1\n",
    );
    let run = start(Some(stubs.path()), "exit 7");
    std::fs::read_to_string(run.out.join("done")).unwrap();
    assert_eq!(
        std::fs::read_to_string(run.out.join("status"))
            .unwrap()
            .trim(),
        "7",
        "the command exits with its own status"
    );
    let log = std::fs::read_to_string(run.data.join("rupd.log")).unwrap();
    let lines: Vec<_> = log.lines().collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0].contains("agent 7") && lines[0].contains("Permission denied"));
    run.stop();
}

fn engine_run(
    engine: &agents::engine_launch::Engine,
    path_first: Option<&Path>,
    body: &str,
) -> Run {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("proj");
    let data = project.join(".roundup");
    let cwd = project.join("work");
    let out = root.path().join("out");
    for dir in [&data, &cwd, &out] {
        std::fs::create_dir_all(dir).unwrap();
    }
    for name in ["ready", "done"] {
        std::process::Command::new("mkfifo")
            .arg(out.join(name))
            .status()
            .unwrap();
    }
    let rup = root.path().join("bin").join("rup");
    std::fs::create_dir_all(rup.parent().unwrap()).unwrap();
    std::fs::write(&rup, "").unwrap();
    script(
        &out.join("run.sh"),
        &format!(
            "echo $$ > {o}/command\nsleep 60 &\necho $! > {o}/child\necho > {o}/ready\n{body}\nwait\n",
            o = out.display()
        ),
    );
    let bin = root.path().join("engine");
    script(
        &bin,
        &format!(
            "[ \"$1\" = --version ] && {{ echo 99.0.0; exit 0; }}\nsleep 60 &\necho $! > {o}/marked\n\"$SHELL\" -c \"sh {o}/run.sh\"\necho $? > {o}/status\necho > {o}/done\nwait\n",
            o = out.display()
        ),
    );
    let (argv, env) = agents::engine_launch::launch(
        engine,
        &agents::engine_launch::Start {
            bin: &bin,
            data: &data,
            cwd: &cwd,
            rup: &rup,
            shell: "/bin/sh",
        },
    )
    .unwrap();
    let mut command = std::process::Command::new(&argv[0]);
    command.args(&argv[1..]).current_dir(&cwd).envs(&env);
    command.env("SHELL", &env["SHELL"]);
    if let Some(dir) = path_first {
        command.env("PATH", format!("{}:/usr/bin:/bin", dir.display()));
    }
    let agent = command.spawn().unwrap();
    std::fs::read_to_string(out.join("ready")).unwrap();
    Run {
        root,
        data,
        out,
        agent,
    }
}

fn engines() -> [agents::engine_launch::Engine; 3] {
    use agents::engine_launch::Engine;
    [Engine::Codex, Engine::OpenCode, Engine::Agy]
}

#[test]
fn lpc5_codex_opencode_and_agy_commands_run_below_the_agent() {
    for engine in &engines() {
        let run = engine_run(engine, None, "");
        let (command, child, marked) = (run.pid("command"), run.pid("child"), run.pid("marked"));
        let agent = niceness(run.agent.id());
        assert!(niceness(command) > agent, "the command is lowered");
        assert!(niceness(child) > agent, "its child is lowered");
        assert_eq!(
            niceness(marked),
            agent,
            "a process that is no command keeps it"
        );
        run.stop();
    }
}

#[test]
fn lpc5_a_refused_priority_still_runs_each_engines_command_and_logs_once() {
    let stubs = tempfile::tempdir().unwrap();
    script(
        &stubs.path().join("nice"),
        "echo 'nice: cannot set niceness: Permission denied' >&2\nexit 1\n",
    );
    for engine in &engines() {
        let run = engine_run(engine, Some(stubs.path()), "exit 7");
        std::fs::read_to_string(run.out.join("done")).unwrap();
        assert_eq!(
            std::fs::read_to_string(run.out.join("status"))
                .unwrap()
                .trim(),
            "7"
        );
        let log = std::fs::read_to_string(run.data.join("rupd.log")).unwrap();
        assert_eq!(log.lines().count(), 1, "{log}");
        assert!(log.contains("agent 7") && log.contains("Permission denied"));
        run.stop();
    }
}
