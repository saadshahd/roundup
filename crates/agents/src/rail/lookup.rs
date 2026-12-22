use crate::id::AgentId;
use rusqlite::{Connection, OptionalExtension, params};

pub fn maker_in(
    db: &Connection,
    id: AgentId,
) -> rusqlite::Result<Option<(String, Option<String>)>> {
    db.query_row(
        "SELECT name,worktree_path FROM nodes WHERE id=?1",
        [id.get()],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
}

pub fn home_in(db: &Connection, id: AgentId) -> rusqlite::Result<Option<String>> {
    db.query_row(
        "WITH RECURSIVE ancestry(id,kind,parent) AS (SELECT id,kind,parent FROM nodes WHERE id=?1 UNION ALL SELECT n.id,n.kind,n.parent FROM nodes n JOIN ancestry a ON n.id=a.parent) SELECT id FROM ancestry WHERE kind IN ('workstream','group') LIMIT 1",
        [id.get()],
        |r| r.get::<_, i64>(0).map(|id| id.to_string()),
    )
    .optional()
}

pub fn is_home_in(db: &Connection, id: AgentId) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM nodes WHERE id=?1 AND kind IN ('workstream','group'))",
        [id.get()],
        |r| r.get(0),
    )
}

pub fn registered_in(db: &Connection, maker: &str, root: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM nodes WHERE id=?1 OR worktree_path=?2)",
        params![maker, root],
        |r| r.get(0),
    )
}
