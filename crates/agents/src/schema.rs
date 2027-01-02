use rusqlite::Connection;
use rusqlite_migration::M;
use std::path::Path;

pub fn open(db: &mut Connection, path: &Path) -> rusqlite::Result<()> {
    #[cfg(feature = "test-support")]
    storage::observe(db);
    if path.file_name().is_some_and(|name| name == "project.db") {
        return Ok(());
    }
    storage::migration::migrate(db, path, migrations())
}

fn migrations() -> Vec<M<'static>> {
    vec![
        M::up(include_str!("../migrations/001/up.sql")),
        M::up(include_str!("../migrations/002/up.sql")),
        M::up(include_str!("../migrations/003/up.sql")),
        M::up(include_str!("../migrations/004/up.sql")),
        M::up(include_str!("../migrations/005/up.sql")),
        M::up(include_str!("../migrations/006/up.sql")),
        M::up(include_str!("../migrations/007/up.sql")),
        M::up(include_str!("../migrations/008/up.sql")),
        M::up(include_str!("../migrations/009/up.sql")),
        M::up(include_str!("../migrations/010/up.sql")),
        M::up(include_str!("../migrations/011/up.sql")),
        M::up(include_str!("../migrations/012/up.sql")),
        M::up(include_str!("../migrations/013/up.sql")),
        M::up(include_str!("../migrations/014/up.sql")),
        M::up(include_str!("../migrations/015/up.sql")),
        M::up(include_str!("../migrations/016/up.sql")),
        M::up(include_str!("../migrations/017/up.sql")),
        M::up(include_str!("../migrations/018/up.sql")),
        M::up(include_str!("../migrations/019/up.sql")),
        M::up(include_str!("../migrations/020/up.sql")),
        M::up(include_str!("../migrations/021/up.sql")),
        M::up(include_str!("../migrations/022/up.sql")),
        M::up(include_str!("../migrations/023/up.sql")),
        M::up(include_str!("../migrations/024/up.sql")),
        M::up(include_str!("../migrations/025/up.sql")),
        M::up(include_str!("../migrations/026/up.sql")),
        M::up(include_str!("../migrations/027/up.sql")),
        M::up(include_str!("../migrations/028/up.sql")),
        M::up(include_str!("../migrations/029/up.sql")),
        M::up(include_str!("../migrations/030/up.sql")),
        M::up(include_str!("../migrations/031/up.sql")),
        M::up(include_str!("../migrations/032/up.sql")),
        M::up(include_str!("../migrations/033/up.sql")),
        M::up(include_str!("../migrations/034/up.sql")),
        M::up(include_str!("../migrations/035/up.sql")),
        M::up(include_str!("../migrations/036/up.sql")),
        M::up(include_str!("../migrations/037/up.sql")),
        M::up(include_str!("../migrations/038/up.sql")),
        M::up(include_str!("../migrations/039/up.sql")),
        M::up(include_str!("../migrations/040/up.sql")),
        M::up(include_str!("../migrations/041/up.sql")),
        M::up(include_str!("../migrations/042/up.sql")),
        M::up(include_str!(
            "../../storage/migrations/project/0106-feedback-drafts.sql"
        )),
        M::up(include_str!(
            "../../storage/migrations/project/0112-given-names.sql"
        )),
        M::up(include_str!(
            "../../storage/migrations/project/0113-instruction-agent-indexes.sql"
        )),
        M::up(include_str!(
            "../../storage/migrations/project/0117-values-kept-across-restart.sql"
        )),
        M::up(include_str!(
            "../../storage/migrations/project/0118-engine-readings.sql"
        )),
        M::up(include_str!(
            "../../storage/migrations/project/0119-put-away.sql"
        )),
        M::up(include_str!("../migrations/043/up.sql")),
        M::up(include_str!("../migrations/044/up.sql")),
        M::up(include_str!(
            "../../storage/migrations/project/0123-engine-reading-windows.sql"
        )),
        M::up(include_str!(
            "../../storage/migrations/project/0124-removal-pending.sql"
        )),
        M::up(include_str!("../migrations/045/up.sql")),
        M::up(include_str!(
            "../../storage/migrations/project/0127-undelivered-index.sql"
        )),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite_migration::Migrations;

    #[test]
    fn n5088a_agents_refuses_a_newer_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.db");
        let known = i64::try_from(migrations().len()).unwrap();
        let stored = known + 1;
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "user_version", stored).unwrap();
        drop(db);

        let mut db = Connection::open(&path).unwrap();
        let message = open(&mut db, &path).unwrap_err().to_string();
        assert!(message.contains(&path.display().to_string()), "{message}");
        assert!(
            message.contains(&format!("database version {stored}")),
            "{message}"
        );
        assert!(
            message.contains(&format!("supports through {known}")),
            "{message}"
        );
        assert!(message.contains("newer or branch build"), "{message}");
        assert!(message.contains("closing roundup"), "{message}");
        drop(db);

        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            stored
        );
        assert_eq!(
            db.query_row(
                "SELECT count(*) FROM sqlite_master WHERE type = 'table'",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
    }

    #[test]
    fn n5420a_agents_refuses_a_divergent_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("agents.db");
        let mut swapped = migrations();
        let known = swapped.len();
        *swapped.last_mut().unwrap() = M::up("CREATE TABLE n5420a_swapped (c);");
        let mut db = Connection::open(&path).unwrap();
        Migrations::new(swapped).to_latest(&mut db).unwrap();
        let schema = |db: &Connection| -> Vec<(String, String)> {
            db.prepare("SELECT name, coalesce(sql, '') FROM sqlite_schema ORDER BY name")
                .unwrap()
                .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .unwrap()
                .map(Result::unwrap)
                .collect()
        };
        let before = schema(&db);
        drop(db);

        let mut db = Connection::open(&path).unwrap();
        let message = open(&mut db, &path).unwrap_err().to_string();
        assert!(message.contains(&path.display().to_string()), "{message}");
        assert!(message.contains("schema differs"), "{message}");
        assert!(
            message.contains(&format!("database version {known}")),
            "{message}"
        );
        assert!(
            message.contains(&format!("supports through {known}")),
            "{message}"
        );
        assert!(message.contains("newer or branch build"), "{message}");
        drop(db);

        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.pragma_query_value(None, "user_version", |row| row.get::<_, i64>(0))
                .unwrap(),
            i64::try_from(known).unwrap()
        );
        assert_eq!(schema(&db), before);
    }
}

#[cfg(test)]
mod retirement_tests {
    use super::*;
    use rusqlite_migration::Migrations;

    #[test]
    fn n5467a_older_store_is_refused_without_changes() {
        for prefix in if migrations().len() == 1 {
            vec![0]
        } else {
            vec![0, migrations().len() - 1]
        } {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("agents.db");
            let mut db = Connection::open(&path).unwrap();
            if prefix > 0 {
                Migrations::new(migrations()[..prefix].to_vec())
                    .to_latest(&mut db)
                    .unwrap();
            }
            let read = if prefix == 0 {
                db.execute_batch("CREATE TABLE retirement_sentinel(value TEXT); INSERT INTO retirement_sentinel VALUES ('keep me');").unwrap();
                "SELECT value FROM retirement_sentinel"
            } else {
                db.execute_batch(
                    "INSERT INTO nodes(kind,name,ord) VALUES('workstream','keep me',0)",
                )
                .unwrap();
                "SELECT name FROM nodes WHERE name='keep me'"
            };
            let schema = |db: &Connection| -> Vec<(String, String)> {
                db.prepare("SELECT name, coalesce(sql, '') FROM sqlite_schema ORDER BY name")
                    .unwrap()
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                    .unwrap()
                    .map(Result::unwrap)
                    .collect()
            };
            let before = schema(&db);
            drop(db);
            for _ in 0..2 {
                let mut db = Connection::open(&path).unwrap();
                let message = open(&mut db, &path).unwrap_err().to_string();
                assert!(
                    message.contains("incompatible with this build"),
                    "{message}"
                );
                assert!(
                    message.contains(&dir.path().display().to_string()),
                    "{message}"
                );
                assert!(
                    message.contains("close roundup") && message.contains("delete"),
                    "{message}"
                );
                assert_eq!(schema(&db), before);
                assert_eq!(
                    db.pragma_query_value(None, "user_version", |r| r.get::<_, i64>(0))
                        .unwrap(),
                    prefix as i64
                );
                assert_eq!(
                    db.query_row(read, [], |r| r.get::<_, String>(0)).unwrap(),
                    "keep me"
                );
            }
        }
    }
}
