#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::disallowed_methods,
    clippy::duplicate_mod
)]

#[path = "../../../apps/desktop/src-tauri/tests/support/isolated_rupd.rs"]
mod isolated_rupd;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::Path;

fn is_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[tokio::test]
async fn sweep_rupd_harness_starts_and_pings() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        dir.path(),
        true,
        |_| {},
    );
    let pid = daemon.child.id();

    let client = rpc::Client::connect(&daemon.socket).await.unwrap();
    let pong = client.request("daemon.ping", ()).await.unwrap();
    assert_eq!(pong["pong"], true);

    drop(daemon);
    assert!(!is_alive(pid), "the Daemon outlived its handle");
}

#[test]
fn r3696c_cold_start_reports_runtime_and_store_phases() {
    let project = tempfile::tempdir().unwrap();
    let log = project.path().join("startup.log");
    let _daemon = rupd_harness::start(
        Path::new(env!("CARGO_BIN_EXE_rupd")),
        project.path(),
        false,
        |command| {
            command.stderr(std::fs::File::create(&log).unwrap());
        },
    );
    let text = std::fs::read_to_string(log).unwrap();
    let phases: serde_json::Value = serde_json::from_str(
        text.lines()
            .find_map(|line| line.strip_prefix("startup: stores "))
            .expect("the real Daemon must retain startup attribution"),
    )
    .unwrap();
    let runtime: f64 = text
        .lines()
        .find_map(|line| line.strip_prefix("rupd: runtime_ms "))
        .expect("runtime creation must be measured before async main")
        .parse()
        .unwrap();
    assert!(runtime.is_finite() && runtime >= 0.0);
    for phase in [
        "storage_ms",
        "base_ms",
        "agents_ms",
        "services_ms",
        "messages_ms",
    ] {
        let millis = phases[phase]
            .as_f64()
            .unwrap_or_else(|| panic!("missing numeric phase {phase}: {text}"));
        assert!(
            millis.is_finite() && millis >= 0.0,
            "invalid {phase}: {text}"
        );
    }
}

#[test]
fn mc59a_a_test_daemon_gets_none_of_the_live_roundup_env_and_its_own_session() {
    let live = [
        "HC_SESSION",
        "HC_TERMINAL_SOCKET",
        "HC_SCOPE",
        "HC_TERMINAL_ID",
        "ROUNDUP_AGENT",
        "ROUNDUP_AGENT_ID",
        "ROUNDUP_DATA_DIR",
        "ROUNDUP_TERMINAL",
        "RUPD_SOCKET",
    ];
    let session = |project: &str| {
        let mut command = std::process::Command::new("rupd");
        let inherited = live.iter().chain(&["PATH", "RUPD_CORE_SESSION"]);
        rupd_harness::isolate(
            &mut command,
            Path::new(project),
            Path::new("/tmp/scratch-home"),
            inherited.map(std::ffi::OsString::from),
        );
        let envs: std::collections::HashMap<String, Option<String>> = command
            .get_envs()
            .map(|(name, value)| {
                (
                    name.to_string_lossy().into_owned(),
                    value.map(|v| v.to_string_lossy().into_owned()),
                )
            })
            .collect();
        for name in live {
            assert_eq!(envs.get(name), Some(&None), "{name} reaches the Daemon");
        }
        assert!(!envs.contains_key("PATH"), "a variable of no roundup stays");
        envs["RUPD_CORE_SESSION"].clone().unwrap()
    };
    let one = session("/tmp/one");
    assert_ne!(one, "roundup");
    assert_eq!(session("/tmp/one"), one, "a restart finds the same session");
    assert_ne!(session("/tmp/two"), one, "another Project gets another");
}

#[test]
fn mc59a_every_rust_test_starts_rupd_through_the_harness() {
    fn sources(dir: &Path, found: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                sources(&path, found);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                found.push(path);
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(&crates).unwrap().flatten() {
        let tests = entry.path().join("tests");
        if tests.is_dir() {
            sources(&tests, &mut found);
        }
    }
    sources(&crates.join("../apps/desktop/src-tauri/tests"), &mut found);
    let harness = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/support/rupd_harness.rs"),
    )
    .unwrap();
    assert!(
        harness.contains("isolate(\n        &mut command,"),
        "the harness's spawn isolates"
    );
    let unguarded: Vec<_> = found
        .iter()
        .filter(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            let starts = text.contains("CARGO_BIN_EXE_rupd")
                || text.contains("with_file_name(\"rupd\")")
                || (text.contains("current_exe()") && text.contains(".join(\"rupd\")"));
            starts
                && !text.contains("rupd_harness::")
                && !text.contains("isolate(")
                && !text.contains("isolated_rupd(")
                && !text.contains("\"--ci\"")
                && !text.contains("CARGO_BIN_EXE_perf")
                && !text.contains("perf::panel_click")
        })
        .collect();
    assert!(
        unguarded.is_empty(),
        "start rupd through rupd_harness: {unguarded:?}"
    );
}

#[test]
fn mc59b_the_harness_core_state_is_under_a_scratch_home() {
    let mut command = std::process::Command::new("rupd");
    let caller = std::env::var_os("HOME");
    rupd_harness::isolate(
        &mut command,
        Path::new("/tmp/one"),
        Path::new("/tmp/scratch-home"),
        Vec::new(),
    );
    let home = command
        .get_envs()
        .find_map(|(name, value)| (name == "HOME").then_some(value).flatten())
        .expect("the harness sets HOME");
    assert_ne!(Some(home.to_owned()), caller);
    assert_eq!(home, "/tmp/scratch-home");
}

#[test]
fn mc59b_a_dropped_harness_rupd_leaves_no_core() {
    use std::os::unix::fs::PermissionsExt;
    let bin = tempfile::tempdir().unwrap();
    let fake = bin.path().join("herdr-core");
    std::fs::write(
        &fake,
        "#!/bin/sh\n[ \"$1 $2\" = \"server stop\" ] && kill \"$(cat \"$HOME/$HC_SESSION.pid\")\"\nexit 0\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = format!(
        "{}:{}",
        bin.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );

    let run = |unwind: bool| {
        let project = tempfile::tempdir().unwrap();
        let daemon = rupd_harness::start(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            project.path(),
            true,
            |command| {
                command.env("PATH", &path);
            },
        );
        let own = daemon
            .core_command(&[])
            .unwrap()
            .get_envs()
            .find_map(|(name, value)| (name == "HC_SESSION").then_some(value).flatten())
            .unwrap()
            .to_owned();
        let scratch = daemon.home().to_owned();
        let mut cores: Vec<_> = [own.as_os_str(), std::ffi::OsStr::new("default")]
            .into_iter()
            .map(|session| {
                std::fs::create_dir_all(scratch.join(".local/state/herdr-core").join(session))
                    .unwrap();
                let core = std::process::Command::new("sleep")
                    .arg("5")
                    .spawn()
                    .unwrap();
                let mut pid_file = session.to_owned();
                pid_file.push(".pid");
                std::fs::write(scratch.join(pid_file), core.id().to_string()).unwrap();
                core
            })
            .collect();
        if unwind {
            let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
                let _held = daemon;
                panic!("a failing test");
            }));
            assert!(caught.is_err());
        } else {
            drop(daemon);
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
        let mut left = 0;
        for core in &mut cores {
            if core.try_wait().unwrap().is_none() {
                left += 1;
                let _ = core.kill();
            }
        }
        assert_eq!(left, 0, "cores outlived their harness");
    };
    run(false);
    run(true);
}

#[test]
fn mc59c_a_configured_home_is_the_one_the_core_is_ended_in() {
    let project = tempfile::tempdir().unwrap();
    let own = tempfile::tempdir().unwrap();
    let mut daemon = rupd_harness::spawn(Path::new("true"), project.path(), false, |command| {
        command
            .env("HOME", own.path())
            .env("RUPD_CORE_SESSION", "mc59c");
    });
    let _ = daemon.child.wait();
    let command = daemon.core_command(&["server", "stop"]).unwrap();
    let home = command
        .get_envs()
        .find_map(|(name, value)| (name == "HOME").then_some(value).flatten())
        .expect("end_core sets HOME");
    assert_eq!(home, own.path());
}

#[test]
fn mc59a_an_app_test_daemon_script_drops_live_env() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let live = [
        ("RUPD_CORE_SESSION", "roundup-dev"),
        ("RUPD_SOCKET", "/live/rupd.sock"),
        ("ROUNDUP_DATA_DIR", "/live/data"),
        ("HC_SESSION", "roundup-dev"),
        ("HOME", "/live/home"),
    ];
    let script = isolated_rupd::isolated_rupd(
        dir.path(),
        Path::new("/usr/bin/env"),
        &home,
        live.iter().map(|(name, value)| (name.into(), value.into())),
    );

    let out = std::process::Command::new(script)
        .env_clear()
        .envs(live)
        .env("RUPD_SOCKET", "/app/rupd.sock")
        .output()
        .unwrap();

    let env = String::from_utf8(out.stdout).unwrap();
    let session = env
        .lines()
        .find_map(|line| line.strip_prefix("RUPD_CORE_SESSION="))
        .unwrap();
    assert!(
        session.starts_with('t') && !session.starts_with("roundup"),
        "{env}"
    );
    assert!(
        env.lines()
            .any(|line| line == format!("HOME={}", home.display())),
        "{env}"
    );
    assert!(
        env.lines().any(|line| line == "RUPD_SOCKET=/app/rupd.sock"),
        "{env}"
    );
    assert!(
        !env.contains("/live") && !env.contains("HC_SESSION"),
        "{env}"
    );
}
