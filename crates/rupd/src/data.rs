use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use sysinfo::{ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, System};

const IDENTIFIER: &str = "dev.roundup.app";

#[expect(
    clippy::disallowed_methods,
    reason = "the data folder is resolved before any Daemon, or Observers, exists"
)]
pub fn data_dir() -> io::Result<PathBuf> {
    resolve(
        std::env::var_os("ROUNDUP_DATA_DIR"),
        std::env::var_os("XDG_DATA_HOME"),
        std::env::var_os("HOME"),
    )
}

fn resolve(
    explicit: Option<std::ffi::OsString>,
    xdg: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> io::Result<PathBuf> {
    if let Some(dir) = explicit.filter(|dir| !dir.is_empty()) {
        return Ok(PathBuf::from(dir));
    }
    let home = home
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::other("neither ROUNDUP_DATA_DIR nor HOME is set"))?;
    if cfg!(target_os = "macos") {
        return Ok(home.join("Library/Application Support").join(IDENTIFIER));
    }
    let base = xdg
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| home.join(".local/share"), PathBuf::from);
    Ok(base.join(IDENTIFIER))
}

pub fn project_data(data: &Path, project: &Path) -> io::Result<PathBuf> {
    let canonical = project.canonicalize()?;
    let digest = Sha256::digest(canonical.as_os_str().as_encoded_bytes());
    let mut hex = String::new();
    for byte in digest.iter().take(8) {
        let _ = write!(hex, "{byte:02x}");
    }
    let name = canonical
        .file_name()
        .map_or_else(|| "root".into(), |name| name.to_string_lossy());
    Ok(data.join("projects").join(format!("{name}-{hex}")))
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockHolder {
    pub pid: u32,
    pub started: u64,
    pub socket: PathBuf,
    #[serde(default)]
    pub former: Vec<PathBuf>,
}

impl LockHolder {
    pub fn of(pid: u32, socket: &Path) -> Option<Self> {
        Some(Self {
            pid,
            started: started_at(pid)?,
            socket: socket.to_owned(),
            former: Vec::new(),
        })
    }

    pub fn running(&self) -> bool {
        started_at(self.pid) == Some(self.started)
    }

    pub fn kill(&self) -> io::Result<()> {
        let pid = i32::try_from(self.pid)
            .ok()
            .and_then(rustix::process::Pid::from_raw)
            .filter(|_| self.running());
        match pid {
            Some(pid) => Ok(rustix::process::kill_process(
                pid,
                rustix::process::Signal::KILL,
            )?),
            None => Ok(()),
        }
    }
}

fn started_at(pid: u32) -> Option<u64> {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&[pid]),
        true,
        ProcessRefreshKind::nothing(),
    );
    system
        .process(pid)
        .filter(|process| {
            !matches!(
                process.status(),
                ProcessStatus::Zombie | ProcessStatus::Dead
            )
        })
        .map(sysinfo::Process::start_time)
}

const LOCK_FILE: &str = "rupd.lock";

pub fn lock_holder(data: &Path, project: &Path) -> Option<LockHolder> {
    let named = fs::read(project_data(data, project).ok()?.join(LOCK_FILE)).ok()?;
    serde_json::from_slice(&named).ok()
}

fn name_holder(lock: &fs::File, socket: &Path, before: Option<LockHolder>) -> io::Result<()> {
    lock.set_len(0)?;
    match LockHolder::of(std::process::id(), socket) {
        Some(mut holder) => {
            if let Some(before) = before {
                holder.former = unheard(&rpc::spool::root()?, before, socket);
            }
            Ok(serde_json::to_writer(lock, &holder)?)
        }
        None => Ok(()),
    }
}

fn unheard(root: &Path, before: LockHolder, socket: &Path) -> Vec<PathBuf> {
    let waits = |former: &PathBuf| {
        !rpc::spool::pending(&rpc::spool::queue(root, former)).is_ok_and(|items| items.is_empty())
    };
    let mut former: Vec<PathBuf> = before.former.into_iter().filter(waits).collect();
    former.push(before.socket);
    former.retain(|path| path != socket);
    former
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
pub fn lock_project(
    data: &Path,
    project: &Path,
    socket: &Path,
    wait: Duration,
) -> io::Result<fs::File> {
    let dir = project_data(data, project)?;
    fs::create_dir_all(&dir)?;
    let path = dir.join(LOCK_FILE);
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&path)?;
    let waiting = file.try_clone()?;
    let (granted, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let locked = rustix::fs::flock(&waiting, rustix::fs::FlockOperation::LockExclusive);
        let _ = granted.send(locked.map(|()| waiting));
    });
    match answer.recv_timeout(wait) {
        Ok(locked) => {
            let lock = locked?;
            name_holder(&lock, socket, lock_holder(data, project))?;
            Ok(lock)
        }
        Err(_) => Err(io::Error::new(
            io::ErrorKind::WouldBlock,
            format!(
                "another rupd already serves {} (it holds {})",
                project.display(),
                path.display()
            ),
        )),
    }
}

pub(crate) fn refuse_old_data(project: &Path) -> Result<(), String> {
    let old = project.join(".roundup");
    if !old.is_dir() {
        return Ok(());
    }
    let entries = fs::read_dir(&old).map_err(|e| format!("{}: {e}", old.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if matches!(&*name, "agents" | "pads")
            || [".db", ".db-wal", ".db-shm"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
        {
            let folder = old.canonicalize().map_err(|e| e.to_string())?;
            return Err(format!(
                "Local data is incompatible with this build. Close roundup; preserve Worktrees and unrelated user files in {}, then delete the obsolete application data there to start fresh.",
                folder.display()
            ));
        }
    }
    Ok(())
}

pub(crate) fn naming_path(project_data: &Path) -> PathBuf {
    let parent = project_data.parent();
    let root = match parent {
        Some(parent) if parent.file_name().is_some_and(|name| name == "projects") => {
            parent.parent().unwrap_or(parent)
        }
        _ => return project_data.join("preferences/preferences.db"),
    };
    root.join("preferences.db")
}

pub fn global_settings(
    root: &Path,
    method: &str,
    params: serde_json::Value,
) -> Result<serde_json::Value, rpc::RpcError> {
    let db = open_naming(&root.join("preferences.db")).map_err(rpc::RpcError::internal)?;
    match method {
        "daemon.getNaming" => rpc::reply(&read_naming(&db).map_err(rpc::RpcError::internal)?),
        "daemon.setNaming" => {
            let settings: contracts::project::NamingSettings = rpc::params(params)?;
            if settings.naming_guide.trim().is_empty() {
                return Err(rpc::RpcError::new(
                    rpc::code::INVALID_PARAMS,
                    "Enter a naming guide before saving.",
                ));
            }
            write_naming(&db, &settings).map_err(rpc::RpcError::internal)?;
            rpc::reply(&())
        }
        "daemon.getReporting" => rpc::reply(&read_reporting(&db).map_err(rpc::RpcError::internal)?),
        "daemon.setReporting" => {
            write_reporting(&db, &rpc::params(params)?).map_err(rpc::RpcError::internal)?;
            rpc::reply(&())
        }
        _ => Err(rpc::RpcError::new(
            rpc::code::METHOD_NOT_FOUND,
            "Unknown global setting",
        )),
    }
}

pub(crate) fn open_naming(path: &Path) -> rusqlite::Result<rusqlite::Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
    }
    let db = rusqlite::Connection::open(path)?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS naming (id INTEGER PRIMARY KEY CHECK(id = 1), automatic_renaming INTEGER NOT NULL, naming_guide TEXT NOT NULL); CREATE TABLE IF NOT EXISTS sharing (id INTEGER PRIMARY KEY CHECK(id = 1), relay TEXT NOT NULL); CREATE TABLE IF NOT EXISTS engines_off (engine TEXT PRIMARY KEY); CREATE TABLE IF NOT EXISTS engines_order (pos INTEGER PRIMARY KEY, engine TEXT NOT NULL); CREATE TABLE IF NOT EXISTS engine_starts (engine TEXT NOT NULL, at INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS engine_counting (id INTEGER PRIMARY KEY CHECK(id = 1), since INTEGER NOT NULL); CREATE TABLE IF NOT EXISTS reporting (id INTEGER PRIMARY KEY CHECK(id = 1), automatic_reports INTEGER NOT NULL)")?;
    db.execute(
        "INSERT OR IGNORE INTO engine_counting VALUES (1, ?1)",
        [provenance::now_ms()],
    )?;
    Ok(db)
}

pub(crate) fn read_naming(
    db: &rusqlite::Connection,
) -> rusqlite::Result<contracts::project::NamingSettings> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT automatic_renaming, naming_guide FROM naming WHERE id = 1",
        [],
        |row| {
            Ok(contracts::project::NamingSettings {
                automatic_renaming: row.get(0)?,
                naming_guide: row.get(1)?,
            })
        },
    )
    .optional()
    .map(Option::unwrap_or_default)
    .map(|mut settings| {
        if settings.naming_guide == contracts::project::NamingSettings::OLD_DEFAULT_GUIDE {
            settings.naming_guide = contracts::project::NamingSettings::DEFAULT_GUIDE.into();
        }
        settings
    })
}

pub(crate) fn write_naming(
    db: &rusqlite::Connection,
    settings: &contracts::project::NamingSettings,
) -> rusqlite::Result<()> {
    db.execute("INSERT INTO naming VALUES (1, ?1, ?2) ON CONFLICT(id) DO UPDATE SET automatic_renaming = excluded.automatic_renaming, naming_guide = excluded.naming_guide",
        rusqlite::params![settings.automatic_renaming, settings.naming_guide])?;
    Ok(())
}

pub(crate) fn read_reporting(
    db: &rusqlite::Connection,
) -> rusqlite::Result<contracts::project::ReportingSettings> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT automatic_reports FROM reporting WHERE id = 1",
        [],
        |row| {
            Ok(contracts::project::ReportingSettings {
                automatic_reports: row.get(0)?,
            })
        },
    )
    .optional()
    .map(Option::unwrap_or_default)
}

pub(crate) fn write_reporting(
    db: &rusqlite::Connection,
    settings: &contracts::project::ReportingSettings,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO reporting VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET automatic_reports = excluded.automatic_reports",
        [settings.automatic_reports],
    )?;
    Ok(())
}

pub(crate) fn read_relay(db: &rusqlite::Connection) -> rusqlite::Result<String> {
    use rusqlite::OptionalExtension;
    db.query_row("SELECT relay FROM sharing WHERE id = 1", [], |row| {
        row.get(0)
    })
    .optional()
    .map(Option::unwrap_or_default)
}

pub(crate) fn write_relay(db: &rusqlite::Connection, relay: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO sharing VALUES (1, ?1) ON CONFLICT(id) DO UPDATE SET relay = excluded.relay",
        [relay],
    )?;
    Ok(())
}

pub(crate) fn read_engines_off(db: &rusqlite::Connection) -> rusqlite::Result<Vec<String>> {
    db.prepare("SELECT engine FROM engines_off ORDER BY engine")?
        .query_map([], |row| row.get(0))?
        .collect()
}

pub(crate) fn write_engine_off(
    db: &rusqlite::Connection,
    engine: &str,
    off: bool,
) -> rusqlite::Result<()> {
    if off {
        db.execute("INSERT OR IGNORE INTO engines_off VALUES (?1)", [engine])?;
    } else {
        db.execute("DELETE FROM engines_off WHERE engine = ?1", [engine])?;
    }
    Ok(())
}

pub(crate) fn read_engine_order(db: &rusqlite::Connection) -> rusqlite::Result<Vec<String>> {
    db.prepare("SELECT engine FROM engines_order ORDER BY pos")?
        .query_map([], |row| row.get(0))?
        .collect()
}

pub(crate) fn write_engine_order(
    db: &rusqlite::Connection,
    order: &[String],
) -> rusqlite::Result<()> {
    let tx = db.unchecked_transaction()?;
    tx.execute("DELETE FROM engines_order", [])?;
    for (pos, engine) in order.iter().enumerate() {
        tx.execute(
            "INSERT INTO engines_order VALUES (?1, ?2)",
            rusqlite::params![pos as i64, engine],
        )?;
    }
    tx.commit()
}

pub(crate) fn write_engine_start(
    db: &rusqlite::Connection,
    engine: &str,
    at: i64,
) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO engine_starts VALUES (?1, ?2)",
        rusqlite::params![engine, at],
    )?;
    db.execute(
        "DELETE FROM engine_starts WHERE at < ?1",
        [at - 30 * 24 * 60 * 60 * 1000],
    )?;
    Ok(())
}

pub(crate) fn read_counting_since(db: &rusqlite::Connection) -> rusqlite::Result<Option<i64>> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT since FROM engine_counting WHERE id = 1",
        [],
        |row| row.get(0),
    )
    .optional()
}

pub(crate) fn read_engine_starts(
    db: &rusqlite::Connection,
    since: i64,
) -> rusqlite::Result<Vec<(String, u32)>> {
    db.prepare(
        "SELECT engine, COUNT(*) FROM engine_starts WHERE at >= ?1 GROUP BY engine ORDER BY engine",
    )?
    .query_map([since], |row| Ok((row.get(0)?, row.get(1)?)))?
    .collect()
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
pub(crate) async fn blocking<T: Send + 'static>(
    path: PathBuf,
    work: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
) -> rusqlite::Result<T> {
    tokio::task::spawn_blocking(move || {
        let db = rusqlite::Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        work(&db)
    })
    .await
    .unwrap_or_else(|err| Err(rusqlite::Error::ToSqlConversionFailure(Box::new(err))))
}

pub(crate) fn read_clear_pads(
    db: &rusqlite::Connection,
    operation: &str,
) -> rusqlite::Result<usize> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT pads FROM clear_pads WHERE operation = ?1",
        [operation],
        |row| row.get::<_, i64>(0),
    )
    .optional()
    .map(|pads| pads.unwrap_or_default().unsigned_abs() as usize)
}

pub(crate) fn read_mark(db: &rusqlite::Connection, agent: &str) -> rusqlite::Result<u64> {
    use rusqlite::OptionalExtension;
    db.query_row(
        "SELECT seq FROM report_marks WHERE agent = ?1",
        [agent],
        |row| row.get::<_, i64>(0),
    )
    .optional()
    .map(|mark| mark.unwrap_or_default().unsigned_abs())
}

pub(crate) fn write_mark(db: &rusqlite::Connection, agent: &str, seq: u64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO report_marks VALUES (?1, ?2) ON CONFLICT(agent) DO UPDATE SET seq = max(seq, excluded.seq)",
        rusqlite::params![agent, i64::try_from(seq).unwrap_or(i64::MAX)],
    )
    .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sp8684m_a_path_is_named_until_its_queue_is_empty() {
        let root = tempfile::tempdir().unwrap();
        let [first, heard, second, now] =
            ["first.sock", "heard.sock", "second.sock", "now.sock"].map(PathBuf::from);
        rpc::spool::append(&rpc::spool::queue(root.path(), &first), "a1:1", "{}").unwrap();
        let before = LockHolder {
            former: vec![first.clone(), heard],
            ..LockHolder::of(std::process::id(), &second).unwrap()
        };

        assert_eq!(unheard(root.path(), before, &now), [first, second]);
    }

    #[test]
    fn rl11661e_a_process_that_only_shares_the_holders_pid_is_never_killed() {
        let mut other = std::process::Command::new("sleep")
            .arg("60")
            .spawn()
            .unwrap();
        let holder = LockHolder::of(other.id(), Path::new("/none.sock")).unwrap();
        let earlier = LockHolder {
            started: holder.started - 1,
            ..holder.clone()
        };

        earlier.kill().unwrap();

        assert!(!earlier.running());
        assert!(holder.running(), "another process was killed");
        holder.kill().unwrap();
        other.wait().unwrap();
        assert!(!holder.running());
    }

    #[test]
    fn n1_two_paths_to_one_folder_have_one_key_and_two_folders_have_two() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("a/app"), tmp.path().join("b/app"));
        fs::create_dir_all(&a).unwrap();
        fs::create_dir_all(&b).unwrap();
        std::os::unix::fs::symlink(&a, tmp.path().join("link")).unwrap();
        let data = tmp.path().join("data");
        let key = |p: &Path| project_data(&data, p).unwrap();
        assert_eq!(key(&a), key(&tmp.path().join("link")));
        assert_ne!(key(&a), key(&b));
        let name = key(&a).file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("app-") && name.len() == "app-".len() + 16);
    }

    fn asset_scope(config: &serde_json::Value) -> (Vec<String>, bool) {
        let scope = &config["app"]["security"]["assetProtocol"]["scope"];
        let (allow, literal) = match scope.as_array() {
            Some(allow) => (allow, true),
            None => (
                scope["allow"].as_array().unwrap(),
                scope["requireLiteralLeadingDot"].as_bool().unwrap_or(true),
            ),
        };
        let allow = allow
            .iter()
            .map(|glob| glob.as_str().unwrap().to_owned())
            .collect();
        (allow, literal)
    }

    #[test]
    fn pa27_a_picture_path_under_a_dot_folder_is_inside_the_asset_scope() {
        let config: serde_json::Value = serde_json::from_str(include_str!(
            "../../../apps/desktop/src-tauri/tauri.conf.json"
        ))
        .unwrap();
        let (allow, literal) = asset_scope(&config);
        assert!(!literal);
        let options = glob::MatchOptions {
            require_literal_separator: true,
            require_literal_leading_dot: literal,
            ..Default::default()
        };
        let path = Path::new("/Users/x/.cache/f/shot.png");
        assert!(allow.iter().any(|scope| {
            glob::Pattern::new(scope)
                .unwrap()
                .matches_path_with(path, options)
        }));
    }

    #[test]
    fn u5984q_a_picture_path_the_daemon_wrote_is_inside_the_asset_scope() {
        let config: serde_json::Value = serde_json::from_str(include_str!(
            "../../../apps/desktop/src-tauri/tauri.conf.json"
        ))
        .unwrap();
        let scopes = asset_scope(&config).0;
        let tmp = tempfile::tempdir().unwrap();
        fs::create_dir_all(tmp.path().join("work")).unwrap();
        fs::create_dir_all(tmp.path().join("real/data")).unwrap();
        std::os::unix::fs::symlink(tmp.path().join("real"), tmp.path().join("link")).unwrap();
        let data = tmp.path().join("link/data");
        let picture = project_data(&data, &tmp.path().join("work"))
            .unwrap()
            .join("pictures/1/a.png");
        fs::create_dir_all(picture.parent().unwrap()).unwrap();
        fs::write(&picture, b"png").unwrap();
        let written = picture.canonicalize().unwrap();
        let app_data = data.canonicalize().unwrap();
        let options = glob::MatchOptions {
            require_literal_separator: true,
            ..Default::default()
        };
        let covered = scopes.iter().any(|scope| {
            let scope = scope.replace("$APPDATA", &app_data.to_string_lossy());
            glob::Pattern::new(&scope)
                .unwrap()
                .matches_path_with(&written, options)
        });
        assert!(covered, "{} is outside {scopes:?}", written.display());
    }

    #[test]
    fn n1_the_default_data_folder_is_the_apps() {
        let dir = resolve(None, None, Some("/h".into())).unwrap();
        let expected = if cfg!(target_os = "macos") {
            "/h/Library/Application Support/dev.roundup.app"
        } else {
            "/h/.local/share/dev.roundup.app"
        };
        assert_eq!(dir, Path::new(expected));
        assert_eq!(
            resolve(Some("/d".into()), None, None).unwrap(),
            Path::new("/d")
        );
    }

    #[test]
    fn n5467b_old_project_data_is_refused_and_worktrees_are_preserved() {
        let tmp = tempfile::tempdir().unwrap();
        let old = tmp.path().join(".roundup");
        fs::create_dir_all(old.join("worktrees/agent-1")).unwrap();
        fs::write(old.join("worktrees/agent-1/work"), "kept").unwrap();
        fs::write(old.join("notes.txt"), "mine").unwrap();
        refuse_old_data(tmp.path()).unwrap();
        fs::write(old.join("agents.db"), "obsolete bytes").unwrap();
        for _ in 0..2 {
            let error = refuse_old_data(tmp.path()).unwrap_err();
            assert!(error.contains(old.to_str().unwrap()), "{error}");
            assert!(
                error.contains("preserve Worktrees and unrelated user files"),
                "{error}"
            );
            assert!(
                error.contains("delete the obsolete application data"),
                "{error}"
            );
            assert_eq!(
                fs::read_to_string(old.join("agents.db")).unwrap(),
                "obsolete bytes"
            );
            assert_eq!(
                fs::read_to_string(old.join("worktrees/agent-1/work")).unwrap(),
                "kept"
            );
            assert_eq!(fs::read_to_string(old.join("notes.txt")).unwrap(), "mine");
        }
    }
}
