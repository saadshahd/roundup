//! SH12: one Tailcat child per shared Workstream, serving `rup share-pipe` under a key made for it.
//! The child is the Workstream's only address: `stop` kills it and deletes the key.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use backon::ExponentialBackoff;
use parking_lot::Mutex;

use crate::extensions::supervise::{next_wait, waits};

pub const VERSION: &str = "v0.8.0";

const ADDRESS_WAIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TailcatError {
    #[error("tailcat {found} found, {VERSION} required")]
    Version { found: String },
    #[error("tailcat failed: {0}")]
    Cli(String),
}

/// A running `tailcat serve` and the full address it printed.
pub trait Child: Send {
    fn address(&self) -> &str;
    fn exited(&mut self) -> bool;
    fn kill(&mut self);
}

/// The `tailcat` binary.
pub trait Cli: Send + Sync {
    fn version(&self) -> Result<String, String>;
    fn genkey(&self, key: &str, relay: &str) -> Result<(), String>;
    fn delete_key(&self, key: &str) -> Result<(), String>;
    fn serve(&self, key: &str) -> Result<Box<dyn Child>, String>;
}

/// The version token of `tailcat`'s answer, refused unless it is `VERSION`.
fn check_version(answer: &str) -> Result<(), TailcatError> {
    let found = answer
        .split_whitespace()
        .find(|t| {
            t.strip_prefix('v')
                .is_some_and(|n| n.starts_with(|c: char| c.is_ascii_digit()))
        })
        .unwrap_or_else(|| answer.trim());
    if found == VERSION {
        Ok(())
    } else {
        Err(TailcatError::Version {
            found: found.to_owned(),
        })
    }
}

/// Refuse a `tailcat` that is not `VERSION`.
pub fn check(cli: &dyn Cli) -> Result<(), TailcatError> {
    check_version(&cli.version().map_err(TailcatError::Cli)?)
}

/// `--region` of `genkey`: the Settings relay's host, or Tailscale's free relays when empty.
fn region(relay: &str) -> String {
    let relay = relay.trim();
    if relay.is_empty() {
        return "auto".to_owned();
    }
    url::Url::parse(relay)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_else(|| relay.to_owned())
}

pub fn genkey_args(key: &str, relay: &str) -> Vec<String> {
    vec![
        "genkey".into(),
        format!("--key={key}"),
        format!("--region={}", region(relay)),
    ]
}

pub fn serve_args(key: &str, rup: &Path) -> Vec<String> {
    vec![
        "serve".to_owned(),
        format!("--key={key}"),
        "--full-address".to_owned(),
        "exec".to_owned(),
        "--".to_owned(),
        rup.to_string_lossy().into_owned(),
        "share-pipe".to_owned(),
    ]
}

/// The sidecar the App bundles beside rupd.
pub struct Binary {
    tailcat: PathBuf,
    rup: PathBuf,
}

impl Binary {
    pub fn beside(exe: &Path) -> Option<Self> {
        let dir = exe.parent()?;
        let tailcat = dir.join("tailcat");
        tailcat.is_file().then(|| Self {
            tailcat,
            rup: dir.join("rup"),
        })
    }

    fn run(&self, args: &[String]) -> Result<String, String> {
        let out = rpc::busy::output(rpc::busy::command(&self.tailcat).args(args))
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr);
            return Err(err.lines().next().unwrap_or("tailcat failed").to_owned());
        }
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

struct Process {
    child: std::process::Child,
    address: String,
}

impl Child for Process {
    fn address(&self) -> &str {
        &self.address
    }
    fn exited(&mut self) -> bool {
        !matches!(self.child.try_wait(), Ok(None))
    }
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Cli for Binary {
    fn version(&self) -> Result<String, String> {
        self.run(&["version".to_owned()])
    }
    fn genkey(&self, key: &str, relay: &str) -> Result<(), String> {
        self.run(&genkey_args(key, relay)).map(drop)
    }
    fn delete_key(&self, key: &str) -> Result<(), String> {
        self.run(&["genkey".into(), format!("--key={key}"), "--delete".into()])
            .map(drop)
    }
    fn serve(&self, key: &str) -> Result<Box<dyn Child>, String> {
        let mut command = rpc::busy::command(&self.tailcat);
        command
            .args(serve_args(key, &self.rup))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped());
        let mut child =
            rpc::busy::counted(&mut command, |c| c.spawn()).map_err(|e| e.to_string())?;
        let stderr = child.stderr.take().ok_or("no stderr")?;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || read_address(BufReader::new(stderr), &tx));
        match rx.recv_timeout(ADDRESS_WAIT) {
            Ok(Ok(address)) => Ok(Box::new(Process { child, address })),
            other => {
                let _ = child.kill();
                let _ = child.wait();
                Err(match other {
                    Ok(Err(line)) if !line.is_empty() => line,
                    _ => "tailcat printed no address".to_owned(),
                })
            }
        }
    }
}

/// SH37: `tailcat serve` prints `Server listening with saved key <key>: <address>` to stderr; reads on so the child never blocks.
fn read_address(mut reader: impl BufRead, tx: &mpsc::Sender<Result<String, String>>) {
    let mut line = String::new();
    let mut sent = false;
    let mut last = String::new();
    while reader.read_line(&mut line).is_ok_and(|n| n > 0) {
        if !line.trim().is_empty() {
            last = line.trim().to_owned();
        }
        if !sent
            && let Some((_, rest)) = line.split_once("Server listening")
            && let Some((_, address)) = rest.split_once(": ")
            && !address.trim().is_empty()
        {
            sent = tx.send(Ok(address.trim().to_owned())).is_ok();
        }
        line.clear();
    }
    if !sent {
        let _ = tx.send(Err(last));
    }
}

struct Served {
    key: String,
    address: String,
    child: Option<Box<dyn Child>>,
    backoff: ExponentialBackoff,
    started_at: i64,
    retry_at: i64,
}

pub struct Tailcat {
    cli: Arc<dyn Cli>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    served: Mutex<HashMap<String, Served>>,
    saved: Mutex<HashSet<String>>,
}

impl Tailcat {
    pub fn new(cli: Arc<dyn Cli>, clock: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        Self {
            cli,
            clock,
            served: Mutex::default(),
            saved: Mutex::default(),
        }
    }

    /// `share.start`: serve `workstream` under its own key, once; the full address of its child.
    pub fn start(&self, workstream: &str, relay: &str) -> Result<String, TailcatError> {
        let mut served = self.served.lock();
        if let Some(s) = served.get(workstream) {
            return Ok(s.address.clone());
        }
        check(&*self.cli)?;
        let key = format!("roundup-{workstream}");
        let kept = self.saved.lock().contains(workstream);
        if !kept {
            let _ = self.cli.delete_key(&key);
            self.cli.genkey(&key, relay).map_err(TailcatError::Cli)?;
        }
        let child = self.cli.serve(&key).map_err(|e| {
            if !kept {
                let _ = self.cli.delete_key(&key);
            }
            TailcatError::Cli(e)
        })?;
        self.saved.lock().remove(workstream);
        let now = (self.clock)();
        let address = child.address().to_owned();
        served.insert(
            workstream.to_owned(),
            Served {
                key,
                address: address.clone(),
                child: Some(child),
                backoff: waits(),
                started_at: now,
                retry_at: now,
            },
        );
        Ok(address)
    }

    pub fn resume(&self, workstream: &str, relay: &str) -> Result<(), TailcatError> {
        self.saved.lock().insert(workstream.to_owned());
        self.start(workstream, relay).map(drop)
    }

    /// Restart each child that exited unasked, once its backoff has passed.
    pub fn supervise(&self) {
        let now = (self.clock)();
        for s in self.served.lock().values_mut() {
            if s.child.as_mut().is_some_and(|c| c.exited()) {
                let ran = Duration::from_millis(u64::try_from(now - s.started_at).unwrap_or(0));
                let wait = next_wait(&mut s.backoff, ran);
                s.retry_at = now + i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
                s.child = None;
            }
            if s.child.is_none()
                && now >= s.retry_at
                && let Ok(child) = self.cli.serve(&s.key)
            {
                s.address = child.address().to_owned();
                s.child = Some(child);
                s.started_at = now;
            } else if s.child.is_none() && now >= s.retry_at {
                let wait = next_wait(&mut s.backoff, Duration::ZERO);
                s.retry_at = now + i64::try_from(wait.as_millis()).unwrap_or(i64::MAX);
            }
        }
    }

    /// `share.stop`: kill the child and delete its key, so the address answers no peer.
    pub fn stop(&self, workstream: &str) {
        if let Some(mut s) = self.served.lock().remove(workstream) {
            if let Some(child) = s.child.as_mut() {
                child.kill();
            }
            let _ = self.cli.delete_key(&s.key);
        }
        self.saved.lock().remove(workstream);
    }

    /// The Workstreams with a child, running or waiting to restart.
    pub fn serving(&self) -> Vec<String> {
        self.served.lock().keys().cloned().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const V0_8_0_STDERR: &str = "# tailcat v0.8.0\n# using relay region auto\n# 🐈 Server listening with saved key \"roundup-1\": tailcat://abc.example:1234/xyz\n";

    #[test]
    fn sh37_the_address_is_read_from_stderr() {
        let (tx, rx) = mpsc::channel();
        read_address(V0_8_0_STDERR.as_bytes(), &tx);
        drop(tx);
        assert_eq!(
            rx.recv().unwrap(),
            Ok("tailcat://abc.example:1234/xyz".to_owned())
        );
        assert!(rx.recv().is_err());
    }

    #[cfg(unix)]
    #[test]
    fn sh37_no_address_line_fails_and_leaves_no_child() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let bin = dir.path().join("tailcat");
        std::fs::write(&bin, "#!/bin/sh\necho '# starting' >&2\n").unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        let err = Binary::beside(&dir.path().join("rupd")).unwrap().serve("k");
        assert_eq!(err.err().as_deref(), Some("# starting"));
    }

    #[cfg(unix)]
    fn fake_tailcat(dir: &Path, script: &str) -> Binary {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("tailcat");
        std::fs::write(&bin, script).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        Binary::beside(&dir.join("rupd")).unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn sh40_serve_execs_the_rup_beside_rupd() {
        let dir = tempfile::tempdir().unwrap();
        let tailcat = fake_tailcat(
            dir.path(),
            "#!/bin/sh\necho \"Server listening with saved key k: $*\" >&2\nsleep 5\n",
        );
        let mut child = tailcat.serve("k").unwrap();
        let rup = dir.path().join("rup");
        assert!(
            child
                .address()
                .ends_with(&format!("exec -- {} share-pipe", rup.display()))
        );
        child.kill();
    }

    #[cfg(unix)]
    #[test]
    fn sh40_an_early_exit_fails_with_tailcat_s_last_stderr_line() {
        let dir = tempfile::tempdir().unwrap();
        let tailcat = fake_tailcat(
            dir.path(),
            "#!/bin/sh\necho '# tailcat' >&2\necho 'exec command: not found' >&2\nexit 1\n",
        );
        assert_eq!(
            tailcat.serve("k").err().as_deref(),
            Some("exec command: not found")
        );
    }
}
