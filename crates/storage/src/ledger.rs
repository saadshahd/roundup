use rusqlite::{OptionalExtension, Transaction};

#[derive(Clone, Copy, Debug)]
pub enum Ledger {
    Pads,
    Todos,
}

impl Ledger {
    fn lookup(self) -> &'static str {
        match self {
            Self::Pads => "SELECT actor, request, record FROM pad_deletions WHERE operation = ?",
            Self::Todos => "SELECT actor, chosen, result FROM todo_deletions WHERE operation = ?",
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Retained {
    Fresh,
    Replay(String),
}

#[derive(Debug)]
pub enum Refusal {
    Conflict,
    Forbidden,
    Sql(rusqlite::Error),
}

impl From<rusqlite::Error> for Refusal {
    fn from(error: rusqlite::Error) -> Self {
        Self::Sql(error)
    }
}

pub fn retain(
    tx: &Transaction,
    ledger: Ledger,
    actor: &str,
    key: &str,
    request: &str,
) -> Result<Retained, Refusal> {
    let row: Option<(String, String, String)> = tx
        .query_row(ledger.lookup(), [key], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let Some((owner, first, receipt)) = row else {
        return Ok(Retained::Fresh);
    };
    if owner != actor {
        return Err(Refusal::Forbidden);
    }
    if first != request {
        return Err(Refusal::Conflict);
    }
    Ok(Retained::Replay(receipt))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn ledger() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE todo_deletions (operation TEXT PRIMARY KEY, actor TEXT, chosen TEXT, result TEXT);
             INSERT INTO todo_deletions VALUES ('k', 'a', '[1]', 'first');",
        )
        .unwrap();
        db
    }

    #[test]
    fn p9a_t6a_the_key_replays_for_its_actor_and_request_only() {
        let mut db = ledger();
        let tx = db.transaction().unwrap();
        let go = |actor, key, request| retain(&tx, Ledger::Todos, actor, key, request);
        assert_eq!(go("a", "new", "[1]").unwrap(), Retained::Fresh);
        assert_eq!(
            go("a", "k", "[1]").unwrap(),
            Retained::Replay("first".into())
        );
        assert!(matches!(go("a", "k", "[2]"), Err(Refusal::Conflict)));
        assert!(matches!(go("b", "k", "[1]"), Err(Refusal::Forbidden)));
    }
}
