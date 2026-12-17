use rusqlite::{Connection, OpenFlags};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const DB: &str = "opencode/opencode.db";
const TABLES: [&str; 2] = ["session_v2", "session"];

fn db_path(var: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let data = match var("XDG_DATA_HOME").filter(|dir| !dir.is_empty()) {
        Some(dir) => PathBuf::from(dir),
        None => PathBuf::from(var("HOME").filter(|dir| !dir.is_empty())?).join(".local/share"),
    };
    Some(data.join(DB))
}

/// OA13: the newest session OpenCode's own store holds for `cwd`, read-only; `None` when the
/// store is missing, unreadable or holds none.
pub(crate) fn session_of(var: &impl Fn(&str) -> Option<OsString>, cwd: &Path) -> Option<String> {
    let db = Connection::open_with_flags(
        db_path(var)?,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let cwd = cwd.to_str()?;
    TABLES.iter().find_map(|table| {
        db.query_row(
            &format!(
                "SELECT id FROM {table} WHERE directory = ?1 ORDER BY time_updated DESC LIMIT 1"
            ),
            [cwd],
            |row| row.get::<_, String>(0),
        )
        .ok()
        .filter(|id| super::hook::is_session_id(id))
    })
}
