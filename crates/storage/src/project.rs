use std::collections::HashMap;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};
use rustix::fs::Access;

use crate::added;
use crate::image::{reference, seed_fresh};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Stamp {
    dev: u64,
    ino: u64,
    schema: i64,
    user: i64,
}

fn prepared() -> &'static Mutex<HashMap<PathBuf, Stamp>> {
    static PREPARED: OnceLock<Mutex<HashMap<PathBuf, Stamp>>> = OnceLock::new();
    PREPARED.get_or_init(|| Mutex::new(HashMap::new()))
}

fn stamp(path: &Path, db: &Connection) -> Option<Stamp> {
    let meta = std::fs::metadata(path).ok()?;
    let schema: i64 = db
        .pragma_query_value(None, "schema_version", |row| row.get(0))
        .ok()?;
    let user: i64 = db
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .ok()?;
    Some(Stamp {
        dev: meta.dev(),
        ino: meta.ino(),
        schema,
        user,
    })
}

fn remember(key: PathBuf, path: &Path, db: &Connection) {
    if let Some(current) = stamp(path, db)
        && let Ok(mut guard) = prepared().lock()
    {
        guard.insert(key, current);
    }
}

fn writable(dir: &Path, path: &Path) -> bool {
    rustix::fs::access(dir, Access::WRITE_OK).is_ok()
        && rustix::fs::access(path, Access::WRITE_OK).is_ok()
}

const ANSWERS: &str = include_str!("../../agents/migrations/003/up.sql");
const ASKS: &str = include_str!("../../agents/migrations/004/up.sql");
const RESIZES: &str = include_str!("../migrations/003/up.sql");

const PAD_REVISIONS: &str = include_str!("../../pads/migrations/002/up.sql");
const ACTIONS: &str = include_str!("../migrations/005/up.sql");
const MCP: &str = include_str!("../../agents/migrations/005/up.sql");

const EVENTS: &str = include_str!("../migrations/006/up.sql");
const FLIGHT: &str = include_str!("../../messages/migrations/002/up.sql");
const WAKES: &str = include_str!("../../messages/migrations/003/up.sql");

const SCHEMA: &str = include_str!("../migrations/001/up.sql");

/// The frozen head (1 to 10), then every `migrations/project/*.sql` that `build.rs` found.
pub fn migrations() -> Vec<M<'static>> {
    let head = [
        SCHEMA,
        ANSWERS,
        RESIZES,
        ASKS,
        ACTIONS,
        PAD_REVISIONS,
        EVENTS,
        MCP,
        FLIGHT,
        WAKES,
    ];
    head.into_iter()
        .chain(added::ADDED.iter().copied())
        .map(M::up)
        .collect()
}

/// OC8734a: a number that rises with every commit to the database `db` is open on, by this
/// connection or another, and with no read: `data_version` counts the commits of other
/// connections, `total_changes` the rows this one changed. A write that changes no row leaves it.
pub fn revision(db: &Connection) -> rusqlite::Result<u64> {
    let others: i64 = db.pragma_query_value(None, "data_version", |row| row.get(0))?;
    Ok(others.unsigned_abs() + db.total_changes())
}

/// A store's own connection to the Project database in `dir`, created and migrated as needed.
pub fn connect(dir: &Path) -> rusqlite::Result<Connection> {
    let path = dir.join("project.db");
    let key = std::path::absolute(&path).unwrap_or_else(|_| path.clone());
    // A failed seed only costs the replay: the migrations below build the same database.
    let seeded = seed_fresh(&path).unwrap_or(false);
    let run = || -> rusqlite::Result<Connection> {
        let mut db = Connection::open(&path)?;
        if seeded {
            remember(key.clone(), &path, &db);
            return Ok(db);
        }
        if writable(dir, &path)
            && let Some(current) = stamp(&path, &db)
            && prepared()
                .lock()
                .ok()
                .is_some_and(|guard| guard.get(&key) == Some(&current))
        {
            return Ok(db);
        }
        refuse_divergent(&db)?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        let stored: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if stored <= migrations().len() as i64 {
            apply(&mut db, migrations())?;
            convert_saved_modes(&db)?;
        }
        remember(key.clone(), &path, &db);
        Ok(db)
    };
    run().map_err(|e| {
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::ReadOnly) {
            return error(format!(
                "{}: attempt to write a readonly database. The file or its folder is read-only; make it writable (chmod u+w on {} and its folder), then reopen the Project. Its data is kept.",
                path.display(),
                path.display()
            ));
        }
        error(format!(
            "{}: {e} To start fresh, close roundup and delete {}.",
            path.display(),
            std::path::absolute(dir)
                .unwrap_or_else(|_| dir.to_path_buf())
                .display()
        ))
    })
}

/// A saved Mode written before Modes became root Agents is a root Workstream holding an opening
/// prompt: make it a root Agent in place, keeping its id, prompt bytes and nested Agents. Kept out
/// of a migration, which MG1 holds additive; it changes no row that is already an Agent.
fn convert_saved_modes(db: &Connection) -> rusqlite::Result<()> {
    db.execute(
        "UPDATE nodes SET kind = 'agent' \
         WHERE kind = 'workstream' AND parent IS NULL AND opening_prompt IS NOT NULL",
        [],
    )
    .map(drop)
}

/// N22: an empty directory holding the real Project schema, for a store's tests; open it with `connect`.
pub fn fixture() -> rusqlite::Result<tempfile::TempDir> {
    let dir = tempfile::tempdir().map_err(|e| error(e.to_string()))?;
    connect(dir.path())?;
    Ok(dir)
}

#[cfg(test)]
pub(crate) fn added_at(sql: &str) -> usize {
    10 + added::ADDED.iter().position(|added| *added == sql).unwrap()
}

fn refuse_divergent(db: &Connection) -> rusqlite::Result<()> {
    let known = migrations().len();
    let stored: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let empty: bool = db.query_row(
        "SELECT NOT EXISTS(SELECT 1 FROM sqlite_schema WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\')",
        [], |r| r.get(0),
    )?;
    if stored <= 0 && !(stored == 0 && empty) {
        return Err(error("Local data is incompatible with this build."));
    }
    if stored > known as i64 {
        // MG3: a database ahead by additive migrations still holds everything this build knows.
        return match crate::migration::missing(db, &reference()?)? {
            None => Ok(()),
            Some(difference) => Err(error(format!(
                "database version {stored}; this build supports through {known}. This database lacks what this build needs ({difference}); it came from a newer or branch build. Use the build that wrote it, or reset this disposable pre-release database after closing roundup."
            ))),
        };
    }
    if stored == 0 {
        return Ok(());
    }
    let reference = if stored == known as i64 {
        reference()?
    } else {
        let mut reference = Connection::open_in_memory()?;
        let known_migrations = migrations();
        let Some(applied) = known_migrations.get(..stored as usize) else {
            return Err(error("Local data is incompatible with this build."));
        };
        apply(&mut reference, applied.to_vec())?;
        reference
    };
    if let Some(difference) = crate::migration::difference(db, &reference)? {
        return Err(error(crate::migration::divergence(
            &difference,
            stored,
            known,
        )));
    }
    Ok(())
}

pub(crate) fn apply(db: &mut Connection, migrations: Vec<M<'_>>) -> rusqlite::Result<()> {
    let count = migrations.len();
    let stored: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Migrations::from_slice(&migrations).to_latest(db).map_err(|error| {
        let message = match &error {
            rusqlite_migration::Error::MigrationDefinition(
                rusqlite_migration::MigrationDefinitionError::DatabaseTooFarAhead,
            ) => format!("database version {stored}; this build supports through {count}. This database came from a newer or branch build. Use the build that wrote it, or reset this disposable pre-release database after closing roundup."),
            rusqlite_migration::Error::RusqliteError { err, .. }
                if err.sqlite_error_code() == Some(rusqlite::ErrorCode::ReadOnly) =>
            {
                return rusqlite::Error::SqliteFailure(
                    rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_READONLY),
                    None,
                );
            }
            rusqlite_migration::Error::RusqliteError { query, .. } => {
                // The library returns the full failed entry's SQL, not only its failed statement.
                let position = migrations.iter().enumerate().find(|(index, migration)| {
                    *index as i64 >= stored && **migration == M::up(query)
                });
                match position {
                    Some((index, _)) => format!("migration {}: {error}", index + 1),
                    None => format!("migration through {count}: {error}"),
                }
            }
            _ => format!("migration through {count}: {error}"),
        };
        self::error(message)
    })
}

pub(crate) fn error(message: impl Into<String>) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(message.into())))
}

#[cfg(test)]
mod readonly_tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    #[test]
    fn s9313a_readonly_project_database_is_reported_without_a_delete_instruction() {
        let dir = tempfile::tempdir().unwrap();
        drop(connect(dir.path()).unwrap());
        let file = dir.path().join("project.db");
        for side in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(dir.path().join(format!("project.db{side}")));
        }
        let before = std::fs::read(&file).unwrap();
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o444)).unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555)).unwrap();

        let refused = connect(dir.path());

        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        let text = refused.err().map(|e| e.to_string()).unwrap_or_default();
        assert!(text.contains("project.db"), "{text}");
        assert!(text.contains("read-only"), "{text}");
        assert!(!text.contains("To start fresh"), "{text}");
        assert_eq!(std::fs::read(&file).unwrap(), before);
    }

    #[test]
    fn n5088a_cached_connect_still_refuses_later_version_change() {
        let dir = tempfile::tempdir().unwrap();
        drop(connect(dir.path()).unwrap());
        let path = dir.path().join("project.db");
        let db = Connection::open(&path).unwrap();
        let bumped = i64::try_from(migrations().len()).unwrap() + 1;
        db.pragma_update(None, "user_version", bumped).unwrap();
        db.execute_batch("DROP TABLE todos;").unwrap();
        drop(db);

        let err = connect(dir.path()).unwrap_err().to_string();
        assert!(err.contains(&format!("database version {bumped}")), "{err}");
    }
}
