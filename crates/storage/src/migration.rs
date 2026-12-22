use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::Connection;
use rusqlite_migration::{M, Migrations};

const ADVICE: &str = "This database came from a newer or branch build. Use the build that wrote it, or reset this disposable pre-release database after closing roundup.";

pub fn migrate(
    db: &mut Connection,
    path: &Path,
    migrations: Vec<M<'static>>,
) -> rusqlite::Result<()> {
    let known = migrations.len();
    let stored: i64 = db.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let absolute = std::path::absolute(path)
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let folder = absolute.parent().unwrap_or(&absolute);
    let fail = |message: String| {
        rusqlite::Error::ToSqlConversionFailure(Box::new(std::io::Error::other(format!(
            "{}: {message} To start fresh, close roundup and delete {}.",
            path.display(),
            folder.display()
        ))))
    };
    let empty = objects(db)?.is_empty();
    if stored < known as i64 && !(stored == 0 && empty) {
        return Err(fail("Local data is incompatible with this build.".into()));
    }
    if stored == known as i64 {
        let mut reference = Connection::open_in_memory()?;
        Migrations::new(migrations.clone())
            .to_latest(&mut reference)
            .map_err(|e| fail(format!("current schema: {e}")))?;
        if let Some(difference) = difference(db, &reference)? {
            return Err(fail(divergence(&difference, stored, known)));
        }
        return Ok(());
    }
    Migrations::new(migrations).to_latest(db).map_err(|error| {
        fail(match error {
            rusqlite_migration::Error::MigrationDefinition(
                rusqlite_migration::MigrationDefinitionError::DatabaseTooFarAhead,
            ) => {
                format!("database version {stored}; this build supports through {known}. {ADVICE}")
            }
            error => format!("migration through {known}: {error}"),
        })
    })
}

pub fn divergence(difference: &str, stored: i64, known: usize) -> String {
    format!(
        "database schema differs from the one this build's migrations build: {difference}; database version {stored}; this build supports through {known}. {ADVICE}"
    )
}

fn objects(db: &Connection) -> rusqlite::Result<BTreeMap<(String, String), String>> {
    db.prepare(
        "SELECT type, name, coalesce(sql, '') FROM sqlite_schema WHERE name NOT LIKE 'sqlite\\_%' ESCAPE '\\'",
    )?
    .query_map([], |row| Ok(((row.get(1)?, row.get(0)?), row.get(2)?)))?
    .collect()
}

fn columns(db: &Connection, table: &str) -> rusqlite::Result<Vec<(String, String)>> {
    db.prepare("SELECT name, type FROM pragma_table_info(?1) ORDER BY cid")?
        .query_map([table], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect()
}

pub fn missing(db: &Connection, previous: &Connection) -> rusqlite::Result<Option<String>> {
    let (have, want) = (objects(db)?, objects(previous)?);
    for (name, kind) in want.keys() {
        if kind != "table" && kind != "index" {
            continue;
        }
        if !have.contains_key(&(name.clone(), kind.clone())) {
            return Ok(Some(format!("{kind} `{name}` is missing")));
        }
        if kind == "table" {
            let have = columns(db, name)?;
            for (column, declared) in columns(previous, name)? {
                match have.iter().find(|(c, _)| *c == column) {
                    None => return Ok(Some(format!("table `{name}` lacks column `{column}`"))),
                    Some((_, t)) if *t != declared => {
                        return Ok(Some(format!(
                            "table `{name}` column `{column}` is `{t}`, not `{declared}`"
                        )));
                    }
                    _ => {}
                }
            }
        }
    }
    Ok(None)
}

pub fn difference(db: &Connection, reference: &Connection) -> rusqlite::Result<Option<String>> {
    let (have, want) = (objects(db)?, objects(reference)?);
    let mut keys: Vec<_> = have.keys().chain(want.keys()).collect();
    keys.sort();
    keys.dedup();
    for key in keys {
        let (name, kind) = (&key.0, &key.1);
        match (have.get(key), want.get(key)) {
            (Some(a), Some(b)) if a == b => continue,
            (None, _) => return Ok(Some(format!("{kind} `{name}` is missing"))),
            (_, None) => {
                return Ok(Some(format!(
                    "{kind} `{name}` is not in this build's schema"
                )));
            }
            _ => {}
        }
        if kind == "table" {
            let (a, b) = (columns(db, name)?, columns(reference, name)?);
            for i in 0..a.len().max(b.len()) {
                if a.get(i) == b.get(i) {
                    continue;
                }
                return Ok(Some(match (a.get(i), b.get(i)) {
                    (_, Some((column, _))) if !a.iter().any(|(c, _)| c == column) => {
                        format!("table `{name}` lacks column `{column}`")
                    }
                    (Some((column, _)), _) if !b.iter().any(|(c, _)| c == column) => {
                        format!(
                            "table `{name}` has column `{column}`, which this build's schema lacks"
                        )
                    }
                    (Some((column, _)), _) => format!("table `{name}` column `{column}` differs"),
                    _ => format!("table `{name}` differs"),
                }));
            }
        }
        return Ok(Some(format!("{kind} `{name}` differs in its SQL")));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn built(sql: &[&'static str]) -> Connection {
        let mut db = Connection::open_in_memory().unwrap();
        Migrations::new(sql.iter().map(|s| M::up(s)).collect())
            .to_latest(&mut db)
            .unwrap();
        db
    }

    #[test]
    fn mg2_new_tables_columns_and_indexes_pass() {
        let previous = built(&["CREATE TABLE a(x INTEGER); CREATE INDEX ax ON a(x);"]);
        let more = built(&[
            "CREATE TABLE a(x INTEGER); CREATE INDEX ax ON a(x); ALTER TABLE a ADD COLUMN w; CREATE TABLE b(y);",
        ]);
        assert_eq!(missing(&more, &previous).unwrap(), None);
    }

    #[test]
    fn mg2_a_table_rebuilt_without_a_column_fails() {
        let previous = built(&["CREATE TABLE a(x INTEGER); CREATE INDEX ax ON a(x);"]);
        let dropped = built(&["CREATE TABLE a(w); CREATE INDEX ax ON a(w);"]);
        assert_eq!(
            missing(&dropped, &previous).unwrap().unwrap(),
            "table `a` lacks column `x`"
        );
        let retyped = built(&["CREATE TABLE a(x TEXT); CREATE INDEX ax ON a(x);"]);
        assert!(
            missing(&retyped, &previous)
                .unwrap()
                .unwrap()
                .contains("not `INTEGER`")
        );
        let unindexed = built(&["CREATE TABLE a(x INTEGER);"]);
        assert_eq!(
            missing(&unindexed, &previous).unwrap().unwrap(),
            "index `ax` is missing"
        );
    }

    #[test]
    fn n5420a_the_first_differing_column_is_named() {
        let reference = built(&["CREATE TABLE a(x); CREATE TABLE z(y);"]);
        let same = built(&["CREATE TABLE z(y); CREATE TABLE a(x);"]);
        assert_eq!(difference(&same, &reference).unwrap(), None);
        let other = built(&["CREATE TABLE a(x, w); CREATE TABLE z(y);"]);
        assert_eq!(
            difference(&reference, &other).unwrap().unwrap(),
            "table `a` lacks column `w`"
        );
        assert_eq!(
            difference(&other, &reference).unwrap().unwrap(),
            "table `a` has column `w`, which this build's schema lacks"
        );
        let missing = built(&["CREATE TABLE a(x);"]);
        assert_eq!(
            difference(&missing, &reference).unwrap().unwrap(),
            "table `z` is missing"
        );
    }
}
