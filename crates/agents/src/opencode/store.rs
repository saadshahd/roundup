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

fn open(var: &impl Fn(&str) -> Option<OsString>) -> Option<Connection> {
    Connection::open_with_flags(
        db_path(var)?,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()
}

pub(crate) fn has_session(var: &impl Fn(&str) -> Option<OsString>, id: &str) -> Option<bool> {
    if !db_path(var)?.try_exists().ok()? {
        return Some(false);
    }
    let db = open(var)?;
    let holds = TABLES.iter().filter_map(|table| {
        db.query_row(
            &format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)"),
            [id],
            |row| row.get(0),
        )
        .ok()
    });
    holds.reduce(|one: bool, other| one || other)
}

pub(crate) fn stored(
    var: &impl Fn(&str) -> Option<OsString>,
    session: &str,
    message: u32,
) -> Option<crate::Stored> {
    let db = open(var)?;
    let id = super::inbox::message_id(session, message);
    [
        ("session_message", crate::Stored::Read),
        ("session_inbox", crate::Stored::Waiting),
    ]
    .into_iter()
    .find_map(|(table, stored)| {
        db.query_row(
            &format!("SELECT 1 FROM {table} WHERE id = ?1"),
            [&id],
            |_| Ok(stored),
        )
        .ok()
    })
}

pub(crate) fn queue_waits(var: &impl Fn(&str) -> Option<OsString>, session: &str) -> bool {
    open(var).is_some_and(|db| {
        db.query_row(
            "SELECT EXISTS (SELECT 1 FROM session_inbox WHERE substr(id, 1, length(?1)) = ?1)",
            [super::inbox::ids_of(session)],
            |row| row.get(0),
        )
        .unwrap_or_default()
    })
}

pub(crate) fn session_of(var: &impl Fn(&str) -> Option<OsString>, cwd: &Path) -> Option<String> {
    let db = open(var)?;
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
