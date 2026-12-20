//! Run-owned App profile, fake vendor and child cleanup shared by native observers.
use crate::launch;
use crate::webview::failure;
use std::{
    io,
    path::{Path, PathBuf},
    process::Stdio,
};
use tokio::process::Command;
#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum Workload {
    Keystroke,
    KeystrokeFlood,
    Frames,
    Idle,
}
/// Starts the Terminal's program: a raw tty, a `ready` line, then `cat`, so each typed byte comes back only through the program.
const SHELL: &str = "#!/bin/sh\nstty raw -echo\necho ready\nexec cat\n";

/// Only the explicit flood build uses this dispatcher. The first warm-up byte selects raw cat;
/// the other Terminal requests yes before any measured input. exec keeps ownership in the PTY child.
const FLOOD_SHELL: &str = r#"#!/bin/sh
stty raw -echo
echo ready
exec python3 -c '
import os
first = os.read(0, 1)
if first == b"y":
    command = first
    while not command.endswith(b"\n"):
        part = os.read(0, 1)
        if not part:
            raise SystemExit(2)
        command += part
        if len(command) > 64:
            raise SystemExit(2)
    if command != b"yes roundup-flood\n":
        raise SystemExit(2)
    os.execv("/usr/bin/yes", ["yes", "roundup-flood"])
os.write(1, first)
os.execlp("cat", "cat")
'
"#;

/// Every perf-created Workstream, including the keystroke run's, uses this fake vendor; no model call.
/// R11183g: runs `argv[1:]` in place of this process (same PID), responsible for itself rather
/// than for the terminal that started the observer, so the App's WebKit helpers name the App.
/// Platform SPI used by Chromium; a missing symbol fails the launch.
const DISCLAIMED_LAUNCH: &str = "import ctypes,os,sys\nc=ctypes.CDLL('/usr/lib/libSystem.B.dylib')\na=ctypes.c_void_p()\nfor r in (c.posix_spawnattr_init(ctypes.byref(a)),c.responsibility_spawnattrs_setdisclaim(ctypes.byref(a),1),c.posix_spawnattr_setflags(ctypes.byref(a),ctypes.c_short(0x40))):\n    if r: sys.exit('disclaimed launch: '+os.strerror(r))\nargv=(ctypes.c_char_p*len(sys.argv))(*[x.encode() for x in sys.argv[1:]],None)\nenv=[f'{k}={v}'.encode() for k,v in os.environ.items()]\nenvp=(ctypes.c_char_p*(len(env)+1))(*env,None)\nr=c.posix_spawn(None,argv[0],None,ctypes.byref(a),argv,envp)\nsys.exit('disclaimed launch: '+os.strerror(r))";
const FAKE_CLAUDE: &[u8] = include_bytes!("../../rup/tests/e2e/fake_claude.py");

fn stage_claude(dir: &Path) -> io::Result<PathBuf> {
    let script = dir.join("fake_claude.py");
    std::fs::write(&script, FAKE_CLAUDE)?;
    let claude = dir.join("claude");
    std::fs::write(
        &claude,
        format!(
            "#!/bin/sh\nexec python3 {} \"$@\"\n",
            shlex::try_quote(&script.to_string_lossy()).map_err(io::Error::other)?
        ),
    )?;

    Ok(claude)
}

/// The frame run's program: the Terminal stream of `docs/motion.md`, 64 lines of 128 bytes with CRLF every 125 ms (64 KiB/s), and whatever is written to the tty echoed back for the report.
// One writer owns stdout: a background cat could splice a stream burst into a large JSON line.
// Python 3 is already required by the native workload drivers; select keeps stdin in the foreground.
pub const FRAMES_SHELL: &str = r#"#!/bin/sh
stty raw -echo
exec python3 -c '
import os, select, sys, time
out = sys.stdout.buffer
out.write(b"ready\n")
out.flush()
n = 0
pending = b""
due = time.monotonic()
while True:
    if time.monotonic() >= due:
        out.write(b"".join((f"{i:08d}" + "0" * 118 + "\r\n").encode() for i in range(n, n + 64)))
        out.flush()
        n += 64
        due = time.monotonic() + 0.125
    if select.select([0], [], [], max(0, due - time.monotonic()))[0]:
        chunk = os.read(0, 65536)
        if not chunk:
            break
        pending += chunk
        if b"\n" in pending:
            line, _ = pending.split(b"\n", 1)
            out.write(line + b"\n")
            out.flush()
            # One report ends the workload; stop load so collection cannot evict it from the log.
            break
'
"#;

fn run_dir() -> io::Result<tempfile::TempDir> {
    tempfile::Builder::new()
        .prefix("perf-run")
        .tempdir_in("/tmp")
}

pub async fn run<T>(
    app: &Path,
    workload: Workload,
    evidence: Option<&Path>,
    report: impl AsyncFnOnce(&Path, u32, &Path) -> io::Result<T>,
) -> io::Result<T> {
    let dir = run_dir()?;
    let shell = dir.path().join("shell");
    let project = dir.path().join("project");

    let data = std::path::absolute(dir.path().join("data"))?;
    let home = std::path::absolute(dir.path().join("home"))?;
    let xdg = std::path::absolute(dir.path().join("xdg"))?;
    std::fs::create_dir(&home)?;
    std::fs::create_dir(&xdg)?;
    let daemon = std::path::absolute(app)?.with_file_name("rupd");
    let wrapper = dir.path().join("rupd");
    // R11183e: absolute, because the App, Daemon and fake vendor each run in their own directory.
    let logs = std::path::absolute(evidence.unwrap_or(dir.path()))?;
    // The App supplies its own data override; reset it at the executable boundary as well.
    std::fs::write(
        &wrapper,
        daemon_script(&data, &daemon, &logs.join("daemon.stderr.log"))?,
    )?;
    std::fs::set_permissions(
        &wrapper,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )?;

    let claude = stage_claude(dir.path())?;
    if workload == Workload::Idle {
        let wrapper = std::fs::read_to_string(&claude)?;
        std::fs::write(
            &claude,
            wrapper.replacen("exec python3", "printf '\\033[1 q'\nexec python3", 1),
        )?;
    }
    std::fs::set_permissions(&claude, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;

    std::fs::create_dir(&project)?;
    std::fs::write(
        &shell,
        match workload {
            Workload::Frames => FRAMES_SHELL,
            Workload::KeystrokeFlood => FLOOD_SHELL,
            _ => SHELL,
        },
    )?;
    std::fs::set_permissions(&shell, std::os::unix::fs::PermissionsExt::from_mode(0o755))?;
    if let Some(logs) = evidence {
        std::fs::copy(&shell, logs.join("shell.sh"))?;
    }

    let mut command = if workload == Workload::Idle && cfg!(target_vendor = "apple") {
        let mut launcher = Command::new("python3");
        launcher.args(["-c", DISCLAIMED_LAUNCH]).arg(app);
        launcher
    } else {
        Command::new(app)
    };
    command.arg(&project);
    if workload != Workload::Idle {
        command.args(["-NSAppSleepDisabled", "YES"]);
    }
    if workload == Workload::Idle {
        // Inherited controls can run arbitrary fixture programs; this idle workload owns them.
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("FAKE_CLAUDE_") {
                command.env_remove(key);
            }
        }
        command.env("ROUNDUP_IDLE_EVIDENCE_DIR", &logs);
        command.env("FAKE_CLAUDE_LAUNCH_LOG", logs.join("fake-launches.jsonl"));
    }
    let session = format!("perf-{}", std::process::id());
    let mut child = command
        .env("SHELL", &shell)
        .env("HOME", &home)
        .env("XDG_DATA_HOME", &xdg)
        .env("HC_SESSION", &session)
        .env("RUPD_CORE_SESSION", &session)
        .env("ROUNDUP_RUPD_BIN", std::path::absolute(&wrapper)?)
        .env("ROUNDUP_RUP_BIN", daemon.with_file_name("rup"))
        .env("ROUNDUP_CLAUDE_BIN", &claude)
        .env("ROUNDUP_PERF_FAKE_CLAUDE", &claude)
        .env("CLAUDE_CONFIG_DIR", home.join(".claude"))
        .env("ROUNDUP_DATA_DIR", &data)
        .env("ROUNDUP_LOG_STDERR", "1")
        .stdout(Stdio::from(std::fs::File::create(
            logs.join("app.stdout.log"),
        )?))
        .stderr(Stdio::from(std::fs::File::create(
            logs.join("app.stderr.log"),
        )?))
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| failure(format!("{}: {err}", app.display())))?;
    let result = async {
        let pid = child.id().ok_or_else(|| failure("the App has no pid"))?;
        let socket = std::env::temp_dir().join(format!("roundup-{pid}.sock"));
        report(&socket, pid, &project).await
    }
    .await;
    let pid = child.id();
    let status = format!("{:?}", child.try_wait());
    let socket_existed = pid.map(|pid| {
        std::env::temp_dir()
            .join(format!("roundup-{pid}.sock"))
            .exists()
    });
    let daemon_alive = daemon_alive(&project);
    let result = result.map_err(|err| {
        let tail = std::fs::read_to_string(logs.join("app.stderr.log")).unwrap_or_default();
        let tail: Vec<_> = tail.lines().rev().take(5).collect();
        if tail.is_empty() {
            err
        } else {
            let tail: Vec<_> = tail.into_iter().rev().collect();
            failure(format!(
                "{err}; App status {status}; stderr tail: {}",
                tail.join(" | ")
            ))
        }
    });
    let collection_error = result.as_ref().err().map(ToString::to_string);
    let result = launch::finish(dir, &mut child, true, result).await;
    if let Some(logs) = evidence {
        std::fs::write(
            logs.join("lifecycle.json"),
            serde_json::to_vec_pretty(&serde_json::json!({
                "pid":pid, "app":app, "workload":workload, "status_before_cleanup":status,
                "collection_error":collection_error, "daemon_alive":daemon_alive,
                "socket_existed_at_cleanup":socket_existed,
                "probe_started":std::fs::read_to_string(logs.join("app.stderr.log"))
                    .is_ok_and(|log| log.contains(PROBE_STARTED)),
                "outcome_error":result.as_ref().err().map(ToString::to_string),
            }))?,
        )?;
    }
    result
}

const PROBE_STARTED: &str = "roundup-keystroke-probe started";

fn daemon_alive(project: &Path) -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    system.processes().values().any(|process| {
        process.name() == "rupd" && process.cmd().iter().any(|arg| arg == project.as_os_str())
    })
}

pub fn daemon_script(data: &Path, daemon: &Path, log: &Path) -> io::Result<String> {
    let [data, daemon, log] = [data, daemon, log].map(|path| {
        let text = path
            .to_str()
            .ok_or_else(|| failure("the perf executable path is not UTF-8"))?;
        shlex::try_quote(text).map_err(io::Error::other)
    });
    Ok(format!(
        "#!/bin/sh\nexport ROUNDUP_DATA_DIR={}\nexec {} \"$@\" 2>>{}\n",
        data?, daemon?, log?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sp9_fake_vendor_is_staged_in_the_run_dir() {
        let dir = tempfile::tempdir().unwrap();
        let claude = stage_claude(dir.path()).unwrap();
        let wrapper = std::fs::read_to_string(&claude).unwrap();
        let script = dir.path().join("fake_claude.py");
        assert!(wrapper.contains(script.to_str().unwrap()));
        assert!(!wrapper.contains(env!("CARGO_MANIFEST_DIR")));
        assert_eq!(std::fs::read(&script).unwrap(), FAKE_CLAUDE);
    }

    #[tokio::test]
    async fn r10921b_lifecycle_evidence_names_the_daemon_socket_and_probe() {
        let stub = |name: &str, logs_probe: bool| {
            let dir = tempfile::tempdir().unwrap();
            let app = dir.path().join(name);
            let line = if logs_probe {
                format!("echo '{PROBE_STARTED}' >&2\n")
            } else {
                String::new()
            };
            let ready = dir.path().join("ready");
            assert!(
                std::process::Command::new("mkfifo")
                    .arg(&ready)
                    .status()
                    .unwrap()
                    .success()
            );
            std::fs::write(
                &app,
                format!(
                    "#!/bin/sh\n{line}echo up > {}\nexec sleep 30\n",
                    ready.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&app, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
            (dir, app, ready)
        };
        for probe in [false, true] {
            let (dir, app, ready) = stub("app", probe);
            let logs = tempfile::tempdir().unwrap();
            run(
                &app,
                Workload::Keystroke,
                Some(logs.path()),
                async |_, _, _| {
                    let ready = ready.clone();
                    tokio::task::spawn_blocking(move || std::fs::read(ready).map(drop))
                        .await
                        .map_err(io::Error::other)?
                },
            )
            .await
            .unwrap();
            let saved: serde_json::Value =
                serde_json::from_slice(&std::fs::read(logs.path().join("lifecycle.json")).unwrap())
                    .unwrap();
            assert_eq!(saved["probe_started"], probe);
            assert_eq!(saved["daemon_alive"], false);
            assert_eq!(saved["socket_existed_at_cleanup"], false);
            drop(dir);
        }
    }

    #[cfg(target_vendor = "apple")]
    #[tokio::test]
    async fn r11183g_the_idle_app_is_responsible_for_itself_under_its_own_pid() {
        let probe = "import ctypes,os\nprint(os.getpid(), ctypes.CDLL('/usr/lib/libSystem.B.dylib').responsibility_get_pid_responsible_for_pid(os.getpid()))";
        let child = Command::new("python3")
            .args(["-c", DISCLAIMED_LAUNCH, "/usr/bin/python3", "-c", probe])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let pid = child.id().unwrap();
        let out = child.wait_with_output().await.unwrap();
        assert!(out.status.success(), "{out:?}");
        assert_eq!(
            String::from_utf8(out.stdout).unwrap().trim(),
            format!("{pid} {pid}")
        );
    }

    #[tokio::test]
    async fn r11183e_fake_vendor_finds_its_launch_log_from_any_directory() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("app");
        let ready = dir.path().join("ready");
        std::fs::write(
            &app,
            format!(
                "#!/bin/sh\ncd / && echo launched >> \"$FAKE_CLAUDE_LAUNCH_LOG\"\necho up > {}\nexec sleep 30\n",
                ready.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&app, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        // A relative evidence folder, as `perf-idle`'s default `target/perf-idle.evidence` is.
        let logs = tempfile::tempdir_in(".").unwrap();
        let relative = Path::new(logs.path().file_name().unwrap());
        run(&app, Workload::Idle, Some(relative), async |_, _, _| {
            for _ in 0..300 {
                if ready.exists() {
                    return Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
            Err(failure("the stub App never started"))
        })
        .await
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(logs.path().join("fake-launches.jsonl")).unwrap(),
            "launched\n"
        );
    }

    #[test]
    fn r10770a_the_run_home_keeps_the_core_socket_path_short() {
        let dir = run_dir().unwrap();
        let socket = dir
            .path()
            .join("home/.local/state/herdr-core/perf-4294967295/perf-4294967295.sock");
        assert!(socket.as_os_str().len() < 103, "{}", socket.display());
    }
}
