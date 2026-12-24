use std::path::PathBuf;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::config::Config;

pub const FACTS_CHANGED: &str = "facts_changed";

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ClaudeBinary {
    path: PathBuf,
    version: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct OpencodeBinary {
    path: PathBuf,
    version: Option<String>,
}

pub async fn claude_binary(
    config: &Config,
    on_late: impl FnOnce() + Send + 'static,
) -> Option<ClaudeBinary> {
    let name = config.claude_bin.clone().unwrap_or_else(|| "claude".into());
    let (path, version) = lookup(config, name, on_late).await?;
    Some(ClaudeBinary { path, version })
}

pub async fn opencode_binary(
    config: &Config,
    on_late: impl FnOnce() + Send + 'static,
) -> Option<OpencodeBinary> {
    let name = config
        .opencode_bin
        .clone()
        .unwrap_or_else(|| "opencode".into());
    let (path, version) = lookup(config, name, on_late).await?;
    Some(OpencodeBinary { path, version })
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GhStatus {
    signed_in: Option<bool>,
}

pub async fn gh_status(
    config: &Config,
    on_late: impl FnOnce() + Send + 'static,
) -> Option<GhStatus> {
    if agents::keychain::paused() {
        find(config, "gh".into()).await?;
        tell_after_unlock(on_late);
        return Some(GhStatus { signed_in: None });
    }
    let (_, signed_in) = probe(
        config,
        "gh".into(),
        on_late,
        |path, search_path| async move {
            let status = Command::new(&path)
                .args(["auth", "status"])
                .env("PATH", search_path)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .status()
                .await
                .ok()?;
            Some(status.success())
        },
    )
    .await?;
    Some(GhStatus { signed_in })
}

fn tell_after_unlock(tell: impl FnOnce() + Send + 'static) {
    static WAITING: AtomicBool = AtomicBool::new(false);
    if WAITING.swap(true, Ordering::Relaxed) {
        return;
    }
    tokio::spawn(async move {
        agents::keychain::wait_while_paused().await;
        WAITING.store(false, Ordering::Relaxed);
        tell();
    });
}

async fn find(config: &Config, name: std::ffi::OsString) -> Option<PathBuf> {
    let search_path = config.search_path.clone();
    agents::lane::unlaned()
        .joined(move || {
            which::which_in(name, Some(search_path), std::env::current_dir().ok()?).ok()
        })
        .await
        .ok()?
}

async fn lookup(
    config: &Config,
    name: std::ffi::OsString,
    on_late: impl FnOnce() + Send + 'static,
) -> Option<(PathBuf, Option<String>)> {
    probe(config, name, on_late, |path, search_path| async move {
        let mut child = Command::new(&path)
            .arg("--version")
            .env("PATH", search_path)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let mut bytes = Vec::new();
        child
            .stdout
            .take()?
            .take(4097)
            .read_to_end(&mut bytes)
            .await
            .ok()?;
        if bytes.len() > 4096 {
            return None;
        }
        if !child.wait().await.ok()?.success() {
            return None;
        }
        let version = String::from_utf8(bytes).ok()?.trim().to_owned();
        if version.is_empty() {
            return None;
        }
        Some(version)
    })
    .await
}

async fn probe<T, F, Fut>(
    config: &Config,
    name: std::ffi::OsString,
    on_late: impl FnOnce() + Send + 'static,
    ask: F,
) -> Option<(PathBuf, Option<T>)>
where
    T: Send + 'static,
    F: FnOnce(PathBuf, std::ffi::OsString) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = Option<T>> + Send + 'static,
{
    let path = find(config, name).await?;
    let search_path = config.search_path.clone();
    let (bound, late_bound) = (config.binary_bound, config.binary_late_bound);
    let mut answer = tokio::spawn({
        let path = path.clone();
        async move {
            tokio::time::timeout(late_bound, ask(path, search_path))
                .await
                .ok()
                .flatten()
        }
    });
    match tokio::time::timeout(bound, &mut answer).await {
        Ok(done) => Some((path, Some(done.ok().flatten()?))),
        Err(_) => {
            tokio::spawn(async move {
                if matches!(answer.await, Ok(Some(_))) {
                    on_late();
                }
            });
            Some((path, None))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::Path;
    use std::time::Duration;

    fn config(dir: &Path) -> Config {
        Config::locate(None, Path::new("/unused/roundup"), dir, 1).unwrap()
    }

    fn executable(path: &Path, body: &str) {
        std::fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[tokio::test]
    async fn s6_binary_uses_configured_override_then_first_executable_on_fake_path() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        executable(&first.join("claude"), "printf 'first'");
        executable(&second.join("claude"), "printf 'second'");
        let search_path = std::env::join_paths([&first, &second]).unwrap();
        let cases = [
            (
                None,
                search_path.clone(),
                Some(ClaudeBinary {
                    path: first.join("claude"),
                    version: Some("first".into()),
                }),
            ),
            (
                Some(second.join("claude").into_os_string()),
                search_path.clone(),
                Some(ClaudeBinary {
                    path: second.join("claude"),
                    version: Some("second".into()),
                }),
            ),
            (
                Some(dir.path().join("absent").into_os_string()),
                search_path,
                None,
            ),
            (None, std::ffi::OsString::new(), None),
        ];
        for (binary, paths, expected) in cases {
            let mut config = config(dir.path());
            config.claude_bin = binary;
            config.search_path = paths;
            assert_eq!(claude_binary(&config, || {}).await, expected);
        }
    }

    #[tokio::test]
    async fn u8334_opencode_uses_configured_override_then_first_executable_on_fake_path() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first");
        let second = dir.path().join("second");
        std::fs::create_dir(&first).unwrap();
        std::fs::create_dir(&second).unwrap();
        executable(&first.join("opencode"), "printf '1.2.3'");
        executable(&second.join("opencode"), "printf '4.5.6'");
        let search_path = std::env::join_paths([&first, &second]).unwrap();
        let cases = [
            (
                None,
                search_path.clone(),
                Some(OpencodeBinary {
                    path: first.join("opencode"),
                    version: Some("1.2.3".into()),
                }),
            ),
            (
                Some(second.join("opencode").into_os_string()),
                search_path.clone(),
                Some(OpencodeBinary {
                    path: second.join("opencode"),
                    version: Some("4.5.6".into()),
                }),
            ),
            (
                Some(dir.path().join("absent").into_os_string()),
                search_path,
                None,
            ),
            (None, std::ffi::OsString::new(), None),
        ];
        for (binary, paths, expected) in cases {
            let mut config = config(dir.path());
            config.opencode_bin = binary;
            config.search_path = paths;
            assert_eq!(opencode_binary(&config, || {}).await, expected);
        }
    }

    fn bounded(dir: &Path, first_ms: u64, second_ms: u64) -> Config {
        let mut config = config(dir);
        config.binary_bound = Duration::from_millis(first_ms);
        config.binary_late_bound = Duration::from_millis(second_ms);
        config
    }

    #[tokio::test]
    async fn s6_a_binary_that_never_answers_is_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        executable(&path, "while :; do :; done");
        let mut config = bounded(dir.path(), 100, 300);
        config.claude_bin = Some(path.clone().into_os_string());
        let started = std::time::Instant::now();
        let answer = tokio::time::timeout(Duration::from_secs(2), claude_binary(&config, || {}))
            .await
            .expect("binary lookup exceeded its bound");
        assert_eq!(
            answer,
            Some(ClaudeBinary {
                path,
                version: None
            })
        );
        assert!(started.elapsed() < Duration::from_millis(250));
    }

    #[tokio::test]
    async fn s6c_a_version_after_the_bound_keeps_the_path_and_reads_pending() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        executable(&path, "/bin/sleep 0.4; printf '2.1.0'");
        let mut config = bounded(dir.path(), 100, 3000);
        config.claude_bin = Some(path.clone().into_os_string());
        assert_eq!(
            claude_binary(&config, || {}).await,
            Some(ClaudeBinary {
                path,
                version: None
            })
        );
    }

    #[tokio::test]
    async fn s6c_a_late_version_emits_facts_changed_with_the_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        executable(&path, "/bin/sleep 0.4; printf '2.1.0'");
        let mut config = bounded(dir.path(), 100, 3000);
        config.claude_bin = Some(path.into_os_string());
        let (told, heard) = tokio::sync::oneshot::channel();
        assert_eq!(
            claude_binary(&config, move || {
                let _ = told.send(());
            })
            .await
            .unwrap()
            .version,
            None
        );
        tokio::time::timeout(Duration::from_secs(5), heard)
            .await
            .unwrap()
            .unwrap();
        config.binary_bound = Duration::from_secs(2);
        assert_eq!(
            claude_binary(&config, || {})
                .await
                .unwrap()
                .version
                .as_deref(),
            Some("2.1.0")
        );
    }

    #[tokio::test]
    async fn s6c_no_program_on_path_is_still_null() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = bounded(dir.path(), 100, 300);
        config.search_path = dir.path().join("empty").into_os_string();
        assert_eq!(claude_binary(&config, || {}).await, None);
        assert_eq!(opencode_binary(&config, || {}).await, None);
        assert_eq!(gh_status(&config, || {}).await, None);
    }

    #[tokio::test]
    async fn s6c_a_binary_that_never_answers_ends_at_the_second_bound() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("claude");
        executable(&path, "while :; do :; done");
        let mut config = bounded(dir.path(), 50, 200);
        config.claude_bin = Some(path.into_os_string());
        let fired = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let flag = fired.clone();
        let answer = claude_binary(&config, move || {
            flag.store(true, std::sync::atomic::Ordering::SeqCst)
        })
        .await;
        assert_eq!(answer.unwrap().version, None);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert!(!fired.load(std::sync::atomic::Ordering::SeqCst));
    }

    #[tokio::test]
    async fn s6c_a_slow_gh_is_pending_not_signed_out() {
        agents::keychain::stand_in(false);
        let dir = tempfile::tempdir().unwrap();
        executable(&dir.path().join("gh"), "/bin/sleep 0.4; exit 1");
        let mut config = bounded(dir.path(), 100, 3000);
        config.search_path = dir.path().as_os_str().to_owned();
        let (told, heard) = tokio::sync::oneshot::channel();
        assert_eq!(
            gh_status(&config, move || {
                let _ = told.send(());
            })
            .await,
            Some(GhStatus { signed_in: None })
        );
        tokio::time::timeout(Duration::from_secs(5), heard)
            .await
            .unwrap()
            .unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn kc12244c_the_app_start_read_is_paused_and_runs_after_the_unlock() {
        let dir = tempfile::tempdir().unwrap();
        let started = dir.path().join("started");
        executable(
            &dir.path().join("gh"),
            &format!("echo \"$@\" >> '{}'", started.display()),
        );
        let mut config = bounded(dir.path(), 5000, 10000);
        config.search_path = dir.path().as_os_str().to_owned();
        let state = agents::keychain::stand_in(true);
        let (told, mut heard) = tokio::sync::oneshot::channel();
        let paused = gh_status(&config, move || {
            let _ = told.send(());
        })
        .await;
        assert_eq!(paused, Some(GhStatus { signed_in: None }));
        tokio::time::sleep(Duration::from_secs(60)).await;
        assert!(heard.try_recv().is_err());
        assert!(!started.exists());
        state.set_locked(false);
        tokio::time::timeout(Duration::from_secs(10), heard)
            .await
            .unwrap()
            .unwrap();
        tokio::time::resume();
        assert_eq!(
            gh_status(&config, || {}).await,
            Some(GhStatus {
                signed_in: Some(true)
            })
        );
        assert_eq!(std::fs::read_to_string(started).unwrap(), "auth status\n");
    }
}
