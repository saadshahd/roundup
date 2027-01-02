mod excerpt;

use std::collections::HashSet;

use contracts::agent::NodeId;
use contracts::search::{FindParams, Found, RemovedAgent, SearchHit, SearchKind};
use excerpt::{excerpt, starts_a_word, unspaced, words};
use rpc::RpcError;
use rusqlite::config::DbConfig;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};

use crate::{Conn, Daemon};

const MOST_HITS: u32 = 50;
const SHORTEST_QUERY: usize = 2;
const SHORTEST_TYPO: usize = 4;
const LONG_WORD: usize = 8;
const MOST_WORDS_BETWEEN: usize = 20;
const FEWEST_WORDS_TO_DROP_ONE: usize = 3;
const INDEXES: [&str; 5] = [
    "orders_fts",
    "details_fts",
    "pads_fts",
    "todos_fts",
    "said_fts",
];

const ORDERS: &str = "
    SELECT a.ask, a.agent, f.name, EXISTS(SELECT 1 FROM nodes WHERE id = CAST(a.agent AS INTEGER))
    FROM orders_fts f JOIN order_asks a ON a.revision = f.rowid
    WHERE orders_fts MATCH ?1 ORDER BY f.rank";
const TAKER: &str = "
    SELECT a.agent, f.name, f.ask, n.id IS NULL,
           (SELECT f.name FROM order_asks o JOIN orders_fts f ON f.rowid = o.revision WHERE o.ask = a.ask ORDER BY o.revision LIMIT 1)
    FROM order_asks a JOIN orders_fts f ON f.rowid = a.revision LEFT JOIN nodes n ON n.id = CAST(a.agent AS INTEGER)
    WHERE a.ask = ?1 ORDER BY n.id IS NULL, a.revision DESC LIMIT 1";
const DETAILS: &str = "
    SELECT a.ask, f.details FROM details_fts f JOIN order_asks a ON a.revision = f.rowid
    WHERE details_fts MATCH ?1 ORDER BY f.rank";
const REMOVED: &str = "
    SELECT (SELECT f.name FROM order_asks o JOIN orders_fts f ON f.rowid = o.revision WHERE o.ask = a.ask ORDER BY o.revision LIMIT 1), json_extract(r.work, '$.ask'), json_extract(r.work, '$.done'), (SELECT max(at) FROM touches WHERE item = 'rail:' || a.agent)
    FROM order_asks a JOIN instruction_revisions r ON r.revision = a.revision
    WHERE a.agent = ?1 AND NOT EXISTS(SELECT 1 FROM nodes WHERE id = CAST(a.agent AS INTEGER))
    ORDER BY a.revision DESC LIMIT 1";
const PADS: &str = "
    SELECT rowid, bm25(pads_fts) FROM pads_fts WHERE pads_fts MATCH ?1";
const TODOS: &str = "SELECT rowid, bm25(todos_fts) FROM todos_fts WHERE todos_fts MATCH ?1";
const SAID: &str = "
    SELECT m.id, m.body, w.id, r.id, w.name, r.name, json_extract(m.from_actor, '$.id'), m.to_id
    FROM said_fts f JOIN messages m ON m.id = f.rowid
    LEFT JOIN nodes w ON w.id = CAST(json_extract(m.from_actor, '$.id') AS INTEGER) AND json_extract(m.from_actor, '$.kind') = 'agent'
    LEFT JOIN nodes r ON r.id = CAST(m.to_id AS INTEGER)
    WHERE said_fts MATCH ?1 ORDER BY f.rank";

const LAST_ASK: &str = "SELECT ask FROM order_asks WHERE agent = ?1 ORDER BY revision DESC LIMIT 1";
const PAD: &str = "SELECT name, name, text FROM pads_fts WHERE rowid = ?1";
const TODO: &str = "SELECT CAST(id AS TEXT), title, body FROM todos WHERE id = ?1";
#[cfg(test)]
pub(crate) const QUERIES: [&str; 10] = [
    ORDERS, TAKER, DETAILS, REMOVED, PADS, TODOS, SAID, LAST_ASK, PAD, TODO,
];

fn prefix(word: &str) -> String {
    format!("\"{word}\"*")
}

fn all(words: &[String]) -> String {
    words
        .iter()
        .map(|word| prefix(word))
        .collect::<Vec<_>>()
        .join(" ")
}

fn together(words: &[String]) -> String {
    match words {
        [word] => prefix(word),
        words => format!("NEAR({}, {MOST_WORDS_BETWEEN})", all(words)),
    }
}

struct Order {
    ask: String,
    live: bool,
    named: bool,
}

struct Taker {
    id: String,
    name: String,
    ask: String,
    removed: bool,
}

struct Search<'a> {
    db: &'a Connection,
    words: &'a [String],
    want: usize,
    hits: Vec<SearchHit>,
    seen: HashSet<(SearchKind, String)>,
    apart: Vec<SearchHit>,
}

impl Search<'_> {
    fn full(&self) -> bool {
        self.hits.len() >= self.want
    }

    fn hit(&self, kind: SearchKind, id: String, title: String, text: &str) -> (SearchHit, bool) {
        let excerpt = excerpt(text, self.words, &title);
        let hit = SearchHit {
            kind,
            id,
            title,
            snippet: excerpt.text,
            ranges: excerpt.ranges,
            removed: false,
            said: None,
        };
        (hit, excerpt.together)
    }

    fn keep(&mut self, hit: SearchHit) {
        if self.seen.insert((hit.kind, hit.id.clone())) {
            self.hits.push(hit);
        }
    }

    fn taker(&self, ask: &str) -> rusqlite::Result<Option<Taker>> {
        self.db
            .prepare_cached(TAKER)?
            .query_row([ask], |row| {
                let removed: bool = row.get(3)?;
                let name: String = row.get(if removed { 4 } else { 1 })?;
                Ok(Taker {
                    id: row.get(0)?,
                    name: first_name(&name),
                    ask: row.get(2)?,
                    removed,
                })
            })
            .optional()
    }

    fn orders(&self) -> rusqlite::Result<Vec<Order>> {
        self.db
            .prepare_cached(ORDERS)?
            .query_map([all(self.words)], |row| {
                let name: String = row.get(2)?;
                Ok(Order {
                    ask: row.get(0)?,
                    named: self.words.iter().all(|word| starts_a_word(&name, word)),
                    live: row.get(3)?,
                })
            })?
            .collect()
    }

    fn takers<'o>(&mut self, orders: impl Iterator<Item = &'o Order>) -> rusqlite::Result<()> {
        for order in orders {
            if self.full() {
                return Ok(());
            }
            let Some(taker) = self.taker(&order.ask)? else {
                continue;
            };
            if self.seen.contains(&(SearchKind::Agent, taker.id.clone())) {
                continue;
            }
            let (mut hit, _) = self.hit(SearchKind::Agent, taker.id, taker.name, &taker.ask);
            hit.removed = taker.removed;
            self.keep(hit);
        }
        Ok(())
    }

    fn things(&mut self) -> rusqlite::Result<()> {
        let query = all(self.words);
        let mut ranked: Vec<(f64, SearchKind, i64)> = Vec::new();
        for (kind, sql) in [(SearchKind::Pad, PADS), (SearchKind::Todo, TODOS)] {
            let mut statement = self.db.prepare_cached(sql)?;
            let rows = statement.query_map([&query], |row| Ok((row.get(1)?, kind, row.get(0)?)))?;
            for row in rows {
                ranked.push(row?);
            }
        }
        ranked.sort_by(|a, b| a.0.total_cmp(&b.0).then(b.2.cmp(&a.2)));
        for (_, kind, row) in ranked {
            if self.full() {
                return Ok(());
            }
            let sql = match kind {
                SearchKind::Pad => PAD,
                _ => TODO,
            };
            let (id, title, text): (String, String, String) = self
                .db
                .prepare_cached(sql)?
                .query_row([row], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?;
            let (hit, together) = self.hit(kind, id, title, &text);
            if together {
                self.keep(hit);
            } else {
                self.apart.push(hit);
            }
        }
        Ok(())
    }

    fn said(&mut self, removed: bool) -> rusqlite::Result<()> {
        let query = together(self.words);
        let mut statement = self.db.prepare_cached(SAID)?;
        let mut rows = statement.query([query])?;
        while !self.full()
            && let Some(row) = rows.next()?
        {
            let on_the_rail = match row.get::<_, Option<i64>>(2)? {
                Some(writer) => Some((writer, row.get(4)?)),
                None => match row.get::<_, Option<i64>>(3)? {
                    Some(reader) => Some((reader, row.get(5)?)),
                    None => None,
                },
            };
            let (id, name) = match on_the_rail {
                Some(_) if removed => continue,
                Some((id, name)) => (id.to_string(), name),
                None if !removed => continue,
                None => match self.left(&row.get::<_, String>(6)?, &row.get::<_, String>(7)?)? {
                    Some(taker) => (taker.id, taker.name),
                    None => continue,
                },
            };
            if self.seen.contains(&(SearchKind::Agent, id.clone())) {
                continue;
            }
            let (mut hit, together) =
                self.hit(SearchKind::Agent, id, name, &row.get::<_, String>(1)?);
            if together {
                hit.removed = removed;
                hit.said = Some(row.get(0)?);
                self.keep(hit);
            }
        }
        Ok(())
    }

    fn left(&self, writer: &str, reader: &str) -> rusqlite::Result<Option<Taker>> {
        for agent in [writer, reader] {
            let ask: Option<String> = self
                .db
                .prepare_cached(LAST_ASK)?
                .query_row([agent], |row| row.get(0))
                .optional()?;
            let taker = match ask {
                Some(ask) => self.taker(&ask)?.filter(|taker| taker.removed),
                None => None,
            };
            if taker.is_some() {
                return Ok(taker);
            }
        }
        Ok(None)
    }

    fn details(&mut self, query: &str, apart: bool) -> rusqlite::Result<()> {
        let mut statement = self.db.prepare_cached(DETAILS)?;
        let mut rows = statement.query([query])?;
        while !self.full()
            && let Some(row) = rows.next()?
        {
            let Some(taker) = self.taker(&row.get::<_, String>(0)?)? else {
                continue;
            };
            if self.seen.contains(&(SearchKind::Agent, taker.id.clone())) {
                continue;
            }
            let (mut hit, together) = self.hit(
                SearchKind::Agent,
                taker.id,
                taker.name,
                &row.get::<_, String>(1)?,
            );
            if together || apart {
                hit.removed = taker.removed;
                self.keep(hit);
            }
        }
        Ok(())
    }

    fn strict(mut self, loose: bool) -> rusqlite::Result<Vec<SearchHit>> {
        let orders = self.orders()?;
        self.takers(orders.iter().filter(|order| order.live))?;
        self.takers(orders.iter().filter(|order| order.named))?;
        if !self.full() {
            self.things()?;
        }
        if !self.full() {
            self.said(false)?;
        }
        self.takers(orders.iter())?;
        if !self.full() && !loose {
            self.said(true)?;
        }
        for hit in std::mem::take(&mut self.apart) {
            self.keep(hit);
        }
        if !self.full() {
            self.details(&together(self.words), false)?;
        }
        Ok(self.hits)
    }
}

fn search<'a>(db: &'a Connection, words: &'a [String], want: usize) -> Search<'a> {
    Search {
        db,
        words,
        want,
        hits: Vec::new(),
        seen: HashSet::new(),
        apart: Vec::new(),
    }
}

#[derive(Default)]
struct Scratch {
    known: Vec<char>,
    two: Vec<usize>,
    one: Vec<usize>,
    row: Vec<usize>,
}

fn slips(word: &[char], known: &str, most: usize, scratch: &mut Scratch) -> usize {
    let length = word.len();
    let Scratch {
        known: chars,
        two,
        one,
        row,
    } = scratch;
    chars.clear();
    chars.extend(known.chars().take(length + most));
    let known = &chars[..];
    let at = |row: &[usize], j: usize| row.get(j).copied().unwrap_or(usize::MAX / 2);
    two.clear();
    one.clear();
    one.extend(0..=known.len());
    for i in 1..=length {
        row.clear();
        row.push(i);
        let mut least = i.min(at(one, 0));
        for j in 1..=known.len() {
            let here = word.get(i - 1);
            let same = usize::from(here != known.get(j - 1));
            let mut cell = (at(one, j - 1) + same)
                .min(at(one, j) + 1)
                .min(at(row, j - 1) + 1);
            if i > 1 && j > 1 && here == known.get(j - 2) && word.get(i - 2) == known.get(j - 1) {
                cell = cell.min(at(two, j - 2) + 1);
            }
            row.push(cell);
            least = least.min(cell).min(at(one, j));
        }
        if least > most {
            return most + 1;
        }
        std::mem::swap(two, one);
        std::mem::swap(one, row);
    }
    (length.saturating_sub(most)..=known.len())
        .map(|j| at(one, j))
        .min()
        .unwrap_or(usize::MAX)
}

fn respelt(db: &Connection, word: &str) -> rusqlite::Result<String> {
    let length = word.chars().count();
    let Some(first) = word.chars().next().filter(|_| length >= SHORTEST_TYPO) else {
        return Ok(word.to_owned());
    };
    let _busy = rpc::busy::pass("nearest_word_scan");
    let most = if length < LONG_WORD { 1 } else { 2 };
    let typed: Vec<char> = word.chars().collect();
    let mut scratch = Scratch::default();
    let mut best: Option<((usize, std::cmp::Reverse<i64>), String)> = None;
    for index in INDEXES {
        db.execute_batch(&format!(
            "CREATE VIRTUAL TABLE IF NOT EXISTS temp.{index}_words USING fts5vocab(main, {index}, row)"
        ))?;
        let mut terms = db.prepare_cached(&format!(
            "SELECT term, doc FROM temp.{index}_words WHERE term >= ?1 AND term < ?2"
        ))?;
        let mut rows = terms.query(params![first.to_string(), format!("{first}\u{10ffff}")])?;
        while let Some(row) = rows.next()? {
            let known: String = row.get(0)?;
            if known.chars().count() + most < length {
                continue;
            }
            let apart = slips(&typed, &known, most, &mut scratch);
            if apart == 0 {
                return Ok(word.to_owned());
            }
            let key = (apart, std::cmp::Reverse(row.get(1)?));
            if apart <= most && best.as_ref().is_none_or(|(least, _)| key < *least) {
                best = Some((key, known));
            }
        }
    }
    Ok(best.map_or_else(|| word.to_owned(), |(_, known)| known))
}

fn loosely(db: &Connection, words: &[String], want: usize) -> rusqlite::Result<Vec<SearchHit>> {
    let words: Vec<String> = words
        .iter()
        .map(|word| respelt(db, word))
        .collect::<Result<_, _>>()?;
    let mut hits = search(db, &words, want).strict(true)?;
    if hits.is_empty() && words.len() >= FEWEST_WORDS_TO_DROP_ONE {
        let mut seen = HashSet::new();
        for dropped in 0..words.len() {
            if hits.len() >= want {
                break;
            }
            let mut kept = words.clone();
            kept.remove(dropped);
            hits.extend(
                search(db, &kept, want)
                    .strict(true)?
                    .into_iter()
                    .filter(|hit| seen.insert((hit.kind, hit.id.clone()))),
            );
        }
    }
    Ok(hits)
}

fn find(db: &Connection, params: &FindParams) -> rusqlite::Result<Found> {
    let words = words(&params.query);
    let letters: usize = words.iter().map(|word| word.chars().count()).sum();
    if letters < SHORTEST_QUERY && !words.iter().any(|word| word.chars().any(unspaced)) {
        return Ok(Found {
            hits: Vec::new(),
            more: false,
            loose: false,
        });
    }
    let limit = params.limit.unwrap_or(MOST_HITS).clamp(1, MOST_HITS) as usize;
    let want = limit + 1;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_QPSG, true)?;
    let _one_view = db.unchecked_transaction()?;
    let mut hits = search(db, &words, want).strict(false)?;
    let exact = !hits.is_empty();
    if !exact {
        hits = loosely(db, &words, want)?;
    }
    let respelt = !exact && !hits.is_empty();
    if hits.len() < want {
        let mut search = search(db, &words, want);
        search.seen = hits.iter().map(|hit| (hit.kind, hit.id.clone())).collect();
        search.hits = hits;
        search.details(&all(&words), true)?;
        hits = search.hits;
    }
    let loose = respelt || hits.is_empty();
    let more = hits.len() > limit;
    hits.truncate(limit);
    Ok(Found { hits, more, loose })
}

fn first_name(name: &str) -> String {
    name.trim_start_matches("Continues ").to_owned()
}

fn removed_agent(db: &Connection, agent: &str) -> rusqlite::Result<Option<RemovedAgent>> {
    db.query_row(REMOVED, [agent], |row| {
        Ok(RemovedAgent {
            name: first_name(&row.get::<_, String>(0)?),
            ask: row.get(1)?,
            done: row.get(2)?,
            removed_at: row.get(3)?,
        })
    })
    .optional()
}

impl Daemon {
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(crate) async fn read_index<T: Send + 'static>(
        &self,
        read: impl FnOnce(&Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> Result<T, RpcError> {
        let path = self.data_dir.join("project.db");
        tokio::task::spawn_blocking(move || {
            let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
            read(&db)
        })
        .await
        .map_err(RpcError::internal)?
        .map_err(RpcError::internal)
    }

    pub(crate) async fn search_find(
        &self,
        _conn: &mut Conn,
        params: FindParams,
    ) -> Result<Found, RpcError> {
        self.read_index(move |db| find(db, &params)).await
    }

    pub(crate) async fn search_removed_agent(
        &self,
        _conn: &mut Conn,
        NodeId { id }: NodeId,
    ) -> Result<RemovedAgent, RpcError> {
        self.read_index(move |db| removed_agent(db, &id))
            .await?
            .ok_or_else(|| RpcError::not_found("No removed Agent has this id"))
    }
}

#[cfg(test)]
mod r12298 {
    fn slips_whole(word: &str, known: &str, most: usize) -> usize {
        let length = word.chars().count();
        (length.saturating_sub(most)..=length + most)
            .map(|upto| known.chars().take(upto).collect::<String>())
            .map(|start| strsim::osa_distance(word, &start))
            .min()
            .unwrap_or(usize::MAX)
    }

    #[test]
    fn r12298_the_bounded_distance_matches_the_whole_scan() {
        let mut s = 7u64;
        let mut w = |n: usize| -> String {
            (0..n)
                .map(|_| {
                    s = s
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    (b'a' + ((s >> 33) % 3) as u8) as char
                })
                .collect()
        };
        for _ in 0..20000 {
            let a = w(4);
            let n = 4;
            let word = w(n + (a.as_bytes()[0] as usize % 5));
            let known = w(1 + a.as_bytes()[1] as usize % 12);
            for most in [1, 2] {
                let typed: Vec<char> = word.chars().collect();
                let x = super::slips(&typed, &known, most, &mut Default::default());
                let y = slips_whole(&word, &known, most);
                assert_eq!(x.min(most + 1), y.min(most + 1), "{word} {known} {most}");
            }
        }
    }
}
