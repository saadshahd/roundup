use rpc::{RpcError, code};
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::guard::marks::PROJECT_DATA;
use crate::id::AgentId;

pub(crate) fn replace_file(path: &Path, value: &Value) -> std::io::Result<()> {
    replace_bytes(path, &serde_json::to_vec_pretty(value)?, true)
}

pub(crate) fn replace_cache(path: &Path, value: &Value) -> std::io::Result<()> {
    replace_bytes(path, &serde_json::to_vec_pretty(value)?, false)
}

pub(crate) fn replace_text(path: &Path, text: &str) -> std::io::Result<()> {
    replace_bytes(path, text.as_bytes(), true)
}

#[cfg(feature = "test-support")]
type WriteHook = std::sync::Arc<dyn Fn(&Path) -> std::io::Result<()> + Send + Sync>;

#[cfg(feature = "test-support")]
static WRITE_HOOK: std::sync::Mutex<Option<WriteHook>> = std::sync::Mutex::new(None);

#[cfg(feature = "test-support")]
pub fn set_write_hook(hook: Option<WriteHook>) {
    *WRITE_HOOK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = hook;
}

fn replace_bytes(path: &Path, bytes: &[u8], durable: bool) -> std::io::Result<()> {
    #[cfg(feature = "test-support")]
    {
        let hook = WRITE_HOOK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(hook) = hook {
            hook(path)?;
        }
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    if durable {
        staged.as_file().sync_all()?;
    }
    if let Ok(existing) = std::fs::symlink_metadata(path)
        && existing.is_file()
    {
        staged.as_file().set_permissions(existing.permissions())?;
    }
    staged.persist(path).map_err(|err| err.error)?;
    Ok(())
}

pub(crate) fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

pub(crate) fn discard_dir(dir: &Path) -> std::io::Result<()> {
    if is_symlink(dir) {
        return std::fs::remove_file(dir);
    }
    match std::fs::remove_dir_all(dir) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

pub(crate) fn version_output(program: &Path) -> Option<String> {
    use wait_timeout::ChildExt;
    const BOUND: std::time::Duration = std::time::Duration::from_secs(5);
    let deadline = std::time::Instant::now() + BOUND;
    let mut child = rpc::busy::command(program)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let (sender, receiver) = std::sync::mpsc::channel();
    crate::lane::thread("engine-version", move || {
        let mut text = String::new();
        let read = std::io::Read::read_to_string(&mut stdout, &mut text);
        let _ = sender.send(read.ok().map(|_| text));
    })?;
    let exited = child.wait_timeout(BOUND).ok().flatten().is_some();
    if !exited {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    receiver
        .recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
        .ok()?
}

pub(crate) struct Bin {
    pub(crate) variable: &'static str,
    pub(crate) name: &'static str,
    pub(crate) product: &'static str,
}

impl Bin {
    pub(crate) fn named(&self, var: impl Fn(&str) -> Option<OsString>) -> OsString {
        var(self.variable)
            .filter(|bin| !bin.is_empty())
            .unwrap_or_else(|| self.name.into())
    }

    pub(crate) fn chosen(&self) -> OsString {
        self.named(|name| std::env::var_os(name))
    }

    fn resolve(&self, var: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, RpcError> {
        let bin = self.named(&var);
        let named = Path::new(&bin);
        let runnable = |file: &Path| {
            std::fs::metadata(file)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
        };
        let found = if named.components().count() > 1 || named.is_absolute() {
            runnable(named).then(|| named.to_owned())
        } else {
            var("PATH").and_then(|paths| {
                std::env::split_paths(&paths)
                    .map(|dir| dir.join(named))
                    .find(|file| runnable(file))
            })
        };
        found.ok_or_else(|| {
            RpcError::internal(format!(
                "{} executable {} not found; install it or set {}",
                self.product,
                named.display(),
                self.variable
            ))
        })
    }
}

fn invalid(message: String) -> RpcError {
    RpcError::new(code::INVALID_PARAMS, message)
}

pub(crate) fn node_id(id: &str) -> Result<AgentId, RpcError> {
    AgentId::parse(id).ok_or_else(|| invalid(format!("{id:?} is not a node id")))
}

pub(crate) fn usable_cwd(cwd: &Path) -> Result<PathBuf, RpcError> {
    let real = cwd
        .canonicalize()
        .map_err(|err| invalid(format!("cwd {} is unusable: {err}", cwd.display())))?;
    if !real.is_dir() {
        return Err(invalid(format!("cwd {} is not a folder", real.display())));
    }
    Ok(real)
}

pub(crate) struct Start {
    pub(crate) id: AgentId,
    pub(crate) program: PathBuf,
    pub(crate) cwd: PathBuf,
    pub(crate) env: BTreeMap<String, String>,
}

impl Start {
    pub(crate) fn checked(
        bin: &Bin,
        var: impl Fn(&str) -> Option<OsString>,
        (id, data): (&str, &Path),
        cwd: &Path,
        rup: &Path,
    ) -> Result<Self, RpcError> {
        let id = node_id(id)?;
        let program = bin.resolve(&var)?;
        let cwd = usable_cwd(cwd)?;
        let rup_dir = rup
            .parent()
            .filter(|dir| rup.is_absolute() && dir.is_absolute())
            .ok_or_else(|| {
                RpcError::internal(format!("rup is not at an absolute path: {}", rup.display()))
            })?;
        let mut env = BTreeMap::from([
            ("ROUNDUP_AGENT_ID".to_owned(), id.to_string()),
            ("ROUNDUP_AGENT".to_owned(), id.to_string()),
            (PROJECT_DATA.to_owned(), data.to_string_lossy().into_owned()),
            ("PATH".to_owned(), path_with(rup_dir, var("PATH"))),
        ]);
        match lower_shell(data) {
            Ok(script) => {
                let real = var("SHELL")
                    .filter(|shell| !shell.is_empty())
                    .unwrap_or_else(|| "/bin/sh".into());
                env.insert("SHELL".to_owned(), script.to_string_lossy().into_owned());
                env.insert(
                    "ROUNDUP_REAL_SHELL".to_owned(),
                    real.to_string_lossy().into_owned(),
                );
            }
            Err(err) => log::warn!(
                "agent {id}: its commands keep their priority, the lowering script was not written: {err}"
            ),
        }
        Ok(Self {
            id,
            program,
            cwd,
            env,
        })
    }
}

const LOWER_SHELL: &str = r#"#!/bin/sh
real="${ROUNDUP_REAL_SHELL:-/bin/sh}"
SHELL="$real"
export SHELL
unset ROUNDUP_REAL_SHELL
if probe=$(nice -n 10 true 2>&1) && [ -z "$probe" ]; then
  exec nice -n 10 "$real" "$@"
fi
printf '%s WARN agents::lower agent %s: a command keeps its priority: %s\n' \
  "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "${ROUNDUP_AGENT:-unknown}" "${probe:-nice failed}" \
  >> "${ROUNDUP_PROJECT_DATA:-/dev/null}/rupd.log" 2>/dev/null
exec "$real" "$@"
"#;

fn lower_shell(data: &Path) -> std::io::Result<PathBuf> {
    let dir = data.join("agents");
    if is_symlink(data) || is_symlink(&dir) {
        return Err(std::io::Error::other("the agents folder is a symlink"));
    }
    let path = dir.join("lower-shell.sh");
    if std::fs::read_to_string(&path).is_ok_and(|have| have == LOWER_SHELL) {
        return Ok(path);
    }
    std::fs::create_dir_all(&dir)?;
    let staged = path.with_extension(format!("sh.{}", std::process::id()));
    std::fs::write(&staged, LOWER_SHELL)?;
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
    std::fs::rename(&staged, &path)?;
    Ok(path)
}

fn path_with(rup_dir: &Path, current: Option<OsString>) -> String {
    let mut path = rup_dir.as_os_str().to_owned();
    if let Some(next) = current.filter(|next| !next.is_empty()) {
        path.push(":");
        path.push(next);
    }
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
pub(crate) fn lingering_engine() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("claude");
    std::fs::write(&path, "#!/bin/sh\necho 2.1.0\nsleep 30 &\n").unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    (dir, path)
}

#[cfg(test)]
mod version_tests {
    use super::version_output;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    fn engine(dir: &tempfile::TempDir, body: &str) -> PathBuf {
        let path = dir.path().join("claude");
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn returns_unknown_within_bound(path: &std::path::Path) {
        let started = Instant::now();
        let version = version_output(path);
        assert!(started.elapsed() < Duration::from_secs(6));
        assert!(version.is_none());
    }

    #[test]
    fn ev12447a_a_child_holding_stdout_ends_the_check_within_5s_as_unknown() {
        let (_dir, path) = super::lingering_engine();
        returns_unknown_within_bound(&path);
    }

    #[test]
    fn ev12447c_a_wrapper_that_exits_cleanly_reports_its_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = engine(&dir, "echo 2.1.0");
        assert_eq!(version_output(&path).as_deref(), Some("2.1.0\n"));
    }
}
