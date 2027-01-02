use crate::Error;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;

use rusqlite::OptionalExtension;

use contracts::agent::{Digest, DigestEntry, DigestItem, NodeKind, RailNode};
use contracts::message::Message;
use contracts::pad::PadRow;
use contracts::todo::TodoRow;
use contracts::{Actor, ActorKind, Kind};

mod projection;
mod state;
mod text;
mod view;
use projection::Projection;
pub use state::{
    DigestNode, DigestState, InitialInputs, MessageSummary, PadSummary, RailDelta, TodoDelta,
    TodoSummary,
};
use text::first_line;
pub(crate) use text::{answers, answers_text, cut, fit, kind_word, replacing, rolled, told_lines};
pub use text::{entry_text, push_body};
use view::{NodeRef, View};

const LAST_BYTES: usize = 120;
const PAD_NAME_BYTES: usize = 32;
const PADS: usize = 4;
const ENTRY_BYTES: usize = 512;
const END_LAST_BYTES: usize = 600;
const END_ENTRY_BYTES: usize = 1024;
const CONTINUATION_NAME_BYTES: usize = 96;
const NO_FINDING: &str = "ended with no finding";
const CHILDREN: usize = 20;
const CUT: &str = "[cut]";

#[derive(Default)]
pub struct Sources<'a> {
    pub nodes: &'a [RailNode],
    pub todos: &'a [TodoRow],
    pub pads: &'a [PadRow],
    pub touches: Vec<contracts::Touch>,
    pub completed: HashMap<String, (String, i64, i64, String)>,
    pub undelivered: HashMap<String, String>,
    pub messages: &'a [Message],
    pub project_key: &'a str,
}

#[derive(Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
struct Told {
    binding: crate::store::Binding,
    completed: Option<String>,
    pads: i64,
    #[serde(default)]
    report: Option<String>,
    entry: DigestEntry,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reported {
    pub id: String,
    pub attempt: String,
    pub result: String,
}

#[derive(Default)]
struct Book {
    named: HashMap<(String, String), i64>,
    told: TellMap,
    noted: HashMap<(String, String), Kind>,
    db: Option<rusqlite::Connection>,
    hold_working: bool,
    last_kind: HashMap<(String, String), Kind>,
    clock: Option<crate::Clock>,
}

#[derive(Default)]
struct TellMap {
    map: HashMap<(String, String), Told>,
    db: Option<rusqlite::Connection>,
}

impl TellMap {
    fn get(&self, key: &(String, String)) -> Option<&Told> {
        self.map.get(key)
    }

    fn contains_key(&self, key: &(String, String)) -> bool {
        self.map.contains_key(key)
    }

    fn keys(&self) -> impl Iterator<Item = &(String, String)> {
        self.map.keys()
    }

    fn insert(&mut self, key: (String, String), told: Told) -> rusqlite::Result<Option<Told>> {
        if let Some(db) = &self.db {
            let json = serde_json::to_string(&told)
                .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
            db.execute(
                "INSERT OR REPLACE INTO door_told (door, child, told) VALUES (?1, ?2, ?3)",
                rusqlite::params![key.0, key.1, json],
            )?;
        }
        Ok(self.map.insert(key, told))
    }

    fn insert_absent(&mut self, key: (String, String), told: Told) -> rusqlite::Result<()> {
        if !self.map.contains_key(&key) {
            self.insert(key, told)?;
        }
        Ok(())
    }

    fn remove(&mut self, key: &(String, String)) -> rusqlite::Result<Option<Told>> {
        if let Some(db) = &self.db {
            db.execute(
                "DELETE FROM door_told WHERE door = ?1 AND child = ?2",
                rusqlite::params![key.0, key.1],
            )?;
        }
        Ok(self.map.remove(key))
    }

    fn insert_queued(
        &mut self,
        key: (String, String),
        told: Told,
        entry: &DigestEntry,
        waking: bool,
    ) -> rusqlite::Result<Option<Told>> {
        if let Some(db) = &self.db {
            let to_sql = |err| rusqlite::Error::ToSqlConversionFailure(Box::new(err));
            let json = serde_json::to_string(&told).map_err(to_sql)?;
            let tx =
                rusqlite::Transaction::new_unchecked(db, rusqlite::TransactionBehavior::Immediate)?;
            let older = tx
                .query_row(
                    "SELECT entry FROM push_intents WHERE door = ?1 AND child = ?2",
                    rusqlite::params![key.0, key.1],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
                .and_then(|json| serde_json::from_str(&json).ok());
            let entry = replacing(entry.clone(), older.as_ref());
            let entry = serde_json::to_string(&entry).map_err(to_sql)?;
            tx.execute(
                "INSERT OR REPLACE INTO door_told (door, child, told) VALUES (?1, ?2, ?3)",
                rusqlite::params![key.0, key.1, json],
            )?;
            tx.execute(
                "INSERT INTO push_intents (door, child, entry, weight, waking) VALUES (?1, ?2, ?3, 1, ?4) \
                 ON CONFLICT (door, child) DO UPDATE SET entry = ?3, weight = weight + 1, \
                 waking = waking OR ?4",
                rusqlite::params![key.0, key.1, entry, waking],
            )?;
            tx.commit()?;
        }
        Ok(self.map.insert(key, told))
    }

    fn record(
        &mut self,
        key: (String, String),
        told: Told,
        push: Option<(&DigestEntry, bool)>,
    ) -> bool {
        let at = format!("{}/{}", key.0, key.1);
        let result = match push {
            Some((entry, waking)) => self.insert_queued(key, told, entry, waking),
            None => self.insert(key, told),
        };
        let Err(err) = result else {
            return true;
        };
        crate::log_failure("told", &format!("{at}: {err}"));
        false
    }
}

impl Book {
    fn unheard<'a>(
        &self,
        key: &(String, String),
        child: NodeRef<'_>,
        from: &'a impl View,
    ) -> Option<&'a Reported> {
        report_of(child, from).filter(|report| {
            self.told
                .get(key)
                .is_none_or(|told| told.report.as_ref() != Some(&report.id))
        })
    }

    fn new_final(&self, key: &(String, String), child: NodeRef<'_>, from: &impl View) -> bool {
        reply_of(child, from).is_some_and(|(turn, _, _, _)| {
            self.told
                .get(key)
                .is_none_or(|was| was.completed.as_ref() != Some(turn))
        })
    }

    fn name(&mut self, key: &(String, String), newest: i64) {
        self.named.insert(key.clone(), newest);
        if let Some(db) = &self.db {
            let _ = db.execute(
                "INSERT OR REPLACE INTO pad_cursors (door, child, newest) VALUES (?1, ?2, ?3)",
                rusqlite::params![key.0, key.1, newest],
            );
        }
    }

    fn forget(&mut self, key: &(String, String)) {
        self.named.remove(key);
        if let Some(db) = &self.db {
            let _ = db.execute(
                "DELETE FROM pad_cursors WHERE door = ?1 AND child = ?2",
                rusqlite::params![key.0, key.1],
            );
        }
    }
}

pub struct Push {
    key: (String, String),
    pub meta: String,
    pub entry: DigestEntry,
    pub waking: bool,
    told: Told,
    before: (Option<i64>, Option<Told>),
    gone: bool,
}

impl Push {
    pub fn subagent(&self) -> &str {
        &self.key.1
    }

    pub(crate) fn kept_back(&self) -> bool {
        self.gone && !self.waking
    }
}

pub struct Intent {
    pub door: String,
    pub child: String,
    pub entry: DigestEntry,
    pub weight: u32,
    pub waking: bool,
}

#[derive(Default)]
pub struct Seen(Mutex<Book>);

impl Seen {
    pub fn open(dir: &Path) -> rusqlite::Result<Self> {
        let db = storage::connect(dir)?;
        let named = db
            .prepare("SELECT door, child, newest FROM pad_cursors")?
            .query_map([], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)))?
            .collect::<rusqlite::Result<HashMap<_, _>>>()?;
        let stored = db
            .prepare("SELECT door, child, told FROM door_told")?
            .query_map([], |row| {
                Ok((
                    (row.get::<_, String>(0)?, row.get::<_, String>(1)?),
                    row.get::<_, String>(2)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let told = stored
            .into_iter()
            .filter_map(|(key, json)| {
                let mut told: Told = serde_json::from_str(&json).ok()?;
                told.binding.1 = told.binding.1.min(1);
                Some((key, told))
            })
            .collect();
        let tell_db = storage::connect(dir)?;
        Ok(Self(Mutex::new(Book {
            named,
            told: TellMap {
                map: told,
                db: Some(tell_db),
            },
            noted: HashMap::new(),
            db: Some(db),
            hold_working: false,
            last_kind: HashMap::new(),
            clock: None,
        })))
    }

    pub fn set_clock(&self, clock: crate::Clock) {
        self.book().clock = Some(clock);
    }

    pub fn hold_working_digests(&self, on: bool) {
        self.book().hold_working = on;
    }

    pub fn holds_working_digests(&self) -> bool {
        self.book().hold_working
    }

    pub fn repeats_last_note(&self, parent: &str, child: &str, kind: Kind) -> bool {
        self.book()
            .noted
            .insert((parent.to_owned(), child.to_owned()), kind)
            == Some(kind)
    }

    pub fn has_unheard_report(&self, parent: &str, child: &str, state: &DigestState) -> bool {
        let key = (parent.to_owned(), child.to_owned());
        View::node(state, child)
            .is_some_and(|node| self.book().unheard(&key, node, state).is_some())
    }

    fn book(&self) -> std::sync::MutexGuard<'_, Book> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn ask(&self, caller: &Actor, id: &str, from: &Sources) -> Result<Digest, Error> {
        self.ask_view(caller, id, &Projection::new(from))
    }

    pub fn ask_state(
        &self,
        caller: &Actor,
        id: &str,
        state: &DigestState,
    ) -> Result<Digest, Error> {
        self.ask_view(caller, id, state)
    }

    fn ask_view(&self, caller: &Actor, id: &str, from: &impl View) -> Result<Digest, Error> {
        let allowed = match caller.kind {
            ActorKind::User => true,
            ActorKind::Agent => caller.id == id,
            ActorKind::Ext | ActorKind::Guest => false,
        };
        let name = |id: &str| {
            from.node(id)
                .map_or("an Agent that is gone", |node| node.name)
        };
        if !allowed {
            let caller_name = if caller.kind == ActorKind::Agent {
                name(&caller.id)
            } else {
                &caller.id
            };
            return Err(Error::forbidden(format!(
                "{caller_name} may not read the digest of {}",
                name(id)
            )));
        }
        let node = from.node(id).ok_or_else(|| Error::not_found(name(id)))?;
        if node.kind != NodeKind::Workstream {
            return Err(Error::conflict(format!("{} is no Door", node.name)));
        }
        let children = from.children(id);
        let mut book = self.book();
        let mut items: Vec<DigestItem> = Vec::new();
        for &child in children.iter().take(CHILDREN) {
            let key = (id.to_owned(), child.id.to_owned());
            let after = book.named.get(&key).copied();
            let unheard = book.unheard(&key, child, from);
            let (entry, newest) = entry(child, id, from, after, unheard, false, false);
            if caller.kind == ActorKind::Agent {
                if let Some(newest) = newest {
                    book.name(&key, newest);
                }
                book.told.record(key, told(&entry, child, from), None);
            }
            let entry = match &book.clock {
                Some(clock) => aged(entry, clock(), last_event_at(child, id, from)),
                None => entry,
            };
            items.push(DigestItem::Child(entry));
        }
        if children.len() > CHILDREN {
            let more = u32::try_from(children.len() - CHILDREN).unwrap_or(u32::MAX);
            items.push(DigestItem::More { more });
        }
        Ok(Digest { children: items })
    }

    pub fn entry_of(&self, child: &str, from: &Sources, tell: bool) -> Option<DigestEntry> {
        self.entry_of_view(child, &Projection::new(from), tell)
    }

    pub fn entry_of_state(
        &self,
        child: &str,
        state: &DigestState,
        tell: bool,
    ) -> Option<DigestEntry> {
        self.entry_of_view(child, state, tell)
    }

    fn entry_of_view(&self, child: &str, from: &impl View, tell: bool) -> Option<DigestEntry> {
        let node = from.node(child).filter(|node| node.status.is_some())?;
        let parent = node.parent.unwrap_or_default().to_owned();
        let mut book = self.book();
        let key = (parent.clone(), child.to_owned());
        let after = book.named.get(&key).copied();
        let unheard = book.unheard(&key, node, from);
        let news = unheard.is_some() || book.new_final(&key, node, from);
        let (entry, newest) = entry(node, &parent, from, after, unheard, news, tell);
        if tell && node.parent.is_some() {
            if let Some(newest) = newest {
                book.name(&key, newest);
            }
            book.told.record(key, told(&entry, node, from), None);
        }
        Some(entry)
    }

    pub fn has_told(&self) -> bool {
        !self.book().told.map.is_empty()
    }

    pub fn baseline(&self, from: &Sources) {
        self.baseline_view(&Projection::new(from));
    }

    pub fn baseline_state(&self, state: &DigestState) {
        self.baseline_view(state);
    }

    fn baseline_view(&self, from: &impl View) {
        let mut book = self.book();
        for (meta, child) in from.pairs() {
            let key = (meta.id.to_owned(), child.id.to_owned());
            if !book.told.contains_key(&key) {
                let after = book.named.get(&key).copied();
                let (entry, _) = entry(child, meta.id, from, after, None, false, false);
                let seen = told(&entry, child, from);
                book.told.record(key, seen, None);
            }
        }
    }

    pub fn changed(&self, from: &Sources) -> Vec<Push> {
        self.changed_view(&Projection::new(from))
    }

    pub(crate) fn changed_state(&self, state: &DigestState) -> Vec<Push> {
        self.changed_view(state)
    }

    pub(crate) fn changed_for(
        &self,
        state: &DigestState,
        children: &[&str],
        removed: &[(String, String)],
    ) -> Vec<Push> {
        if children.is_empty() && removed.is_empty() {
            return Vec::new();
        }
        let mut book = self.book();
        let mut pushes = Vec::new();
        let mut compared: Vec<&str> = Vec::new();
        for &id in children {
            compared.push(id);
            if View::node(state, id).is_some_and(|node| node.kind == NodeKind::Workstream) {
                compared.extend(View::children(state, id).into_iter().map(|child| child.id));
            }
        }
        for &child_id in &compared {
            let Some(child) = View::node(state, child_id).filter(|node| node.status.is_some())
            else {
                continue;
            };
            let Some(parent_id) = child.parent else {
                continue;
            };
            let Some(meta) = View::node(state, parent_id) else {
                continue;
            };
            if let Some(push) = compare_pair(&mut book, meta, child, state) {
                pushes.push(push);
            }
        }
        for key in removed {
            if let Some(push) = farewell_key(&mut book, key.clone(), state) {
                pushes.push(push);
            }
        }
        pushes
    }

    fn changed_view(&self, from: &impl View) -> Vec<Push> {
        let mut book = self.book();
        let mut pushes = Vec::new();
        for (meta, child) in from.pairs() {
            if let Some(push) = compare_pair(&mut book, meta, child, from) {
                pushes.push(push);
            }
        }
        pushes.extend(farewells(&mut book, from));
        pushes
    }

    pub fn intents(&self) -> Vec<Intent> {
        let book = self.book();
        let Some(db) = &book.db else {
            return Vec::new();
        };
        db.prepare("SELECT door, child, entry, weight, waking FROM push_intents ORDER BY rowid")
            .and_then(|mut stmt| {
                stmt.query_map([], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, u32>(3)?,
                        row.get::<_, bool>(4)?,
                    ))
                })?
                .collect::<rusqlite::Result<Vec<_>>>()
            })
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(door, child, entry, weight, waking)| {
                Some(Intent {
                    door,
                    child,
                    entry: serde_json::from_str(&entry).ok()?,
                    weight,
                    waking,
                })
            })
            .collect()
    }

    pub fn release(&self, push: Push) {
        let mut book = self.book();
        if push.gone {
            let at = format!("{}/{}", push.key.0, push.key.1);
            if let Err(err) = book.told.insert_absent(push.key, push.told) {
                crate::log_failure("told", &format!("{at}: {err}"));
            }
            return;
        }
        if book.told.get(&push.key) != Some(&push.told) {
            return;
        }
        match push.before.0 {
            Some(named) => book.name(&push.key, named),
            None => book.forget(&push.key),
        }
        let at = format!("{}/{}", push.key.0, push.key.1);
        let undone = match push.before.1 {
            Some(told) => book.told.insert(push.key, told).map(drop),
            None => book.told.remove(&push.key).map(drop),
        };
        if let Err(err) = undone {
            crate::log_failure("told", &format!("{at}: {err}"));
        }
    }
}

fn is_flip(was: &Told, now: &Told) -> bool {
    let flips = |kind| matches!(kind, Kind::Idle | Kind::Working);
    flips(was.entry.kind) && flips(now.entry.kind) && was.entry.last == now.entry.last
}

const STARTING: &str = "starting";

fn compare_pair(
    book: &mut Book,
    meta: NodeRef<'_>,
    child: NodeRef<'_>,
    from: &impl View,
) -> Option<Push> {
    let starting = !child.is_end()
        && child.terminal_id.is_none()
        && child
            .status
            .is_some_and(|status| status.kind == Kind::Working && status.label == STARTING);
    let key = (meta.id.to_owned(), child.id.to_owned());
    let after = book.named.get(&key).copied();
    let unheard = book.unheard(&key, child, from);
    let new_final = book.new_final(&key, child, from);
    let news = new_final || unheard.is_some();
    let (entry, newest) = entry(child, meta.id, from, after, unheard, news, false);
    let mut now = told(&entry, child, from);
    book.last_kind.insert(key.clone(), now.entry.kind);
    if book
        .told
        .get(&key)
        .is_some_and(|was| was.binding > now.binding)
    {
        return None;
    }
    if meta.kind != NodeKind::Workstream && !news {
        return None;
    }
    let attention = matches!(now.entry.kind, Kind::Error | Kind::NeedsYou);
    let question_turn = from
        .completed_of(child.id)
        .is_some_and(|(_, started, _, _)| question_since(child, from, *started));
    let moved = book.told.get(&key).map_or(
        !starting || now.entry.todos > 0 || !entry.pads.is_empty(),
        |was| {
            (was.entry.kind != now.entry.kind
                && !starting
                && !is_flip(was, &now)
                && !attention
                && !(question_turn && matches!(now.entry.kind, Kind::Idle | Kind::Working)))
                || (!starting && now.completed.is_some() && was.completed != now.completed)
                || (unheard.is_some() && !attention)
                || was.entry.todos != now.entry.todos
                || (!entry.pads.is_empty() && now.pads > was.pads)
        },
    );
    if !moved
        && attention
        && book
            .told
            .get(&key)
            .is_some_and(|was| was.entry.kind != now.entry.kind)
    {
        now.report = book.told.get(&key).and_then(|was| was.report.clone());
        book.told.record(key.clone(), now.clone(), None);
    }
    let quiet_finish = moved
        && !news
        && book.told.get(&key).is_some_and(|was| {
            was.entry.kind == Kind::Idle
                && now.entry.kind == Kind::Done
                && now.entry.todos == 0
                && was.entry.todos == 0
                && was.pads == now.pads
                && was.completed == now.completed
        });
    if quiet_finish {
        book.told.record(key, now, None);
        return None;
    }
    if !moved {
        return None;
    }
    let noted = book.noted.get(&key).copied();
    let repeated = now.entry.kind == Kind::Done
        && book
            .told
            .get(&key)
            .is_none_or(|was| was.entry.kind != Kind::Done)
        && book.noted.insert(key.clone(), Kind::Done) == Some(Kind::Done)
        && !news;
    let ends = new_final && child.is_end()
        || book
            .told
            .get(&key)
            .is_none_or(|was| was.entry.kind != now.entry.kind);
    let mut pushed = if ends {
        self::entry(child, meta.id, from, after, unheard, news, true).0
    } else {
        entry
    };
    let repeats = ends && repeats_report(child, meta.id, from, &pushed);
    if repeats {
        pushed.last = cut(&child.label(), LAST_BYTES);
        pushed.answered = false;
    }
    let nothing_else = repeats
        && pushed.todos == 0
        && pushed.pads.is_empty()
        && child.status.is_some_and(|s| s.kind != Kind::Error);
    let repeated = repeated || nothing_else;
    let before = (after, book.told.get(&key).cloned());
    let waking = ends && child.is_end();
    let queued = (!repeated).then_some((&pushed, waking));
    if !book.told.record(key.clone(), now.clone(), queued) {
        match noted {
            Some(kind) => book.noted.insert(key, kind),
            None => book.noted.remove(&key),
        };
        return None;
    }
    if let Some(newest) = newest {
        book.name(&key, newest);
    }
    if repeated {
        return None;
    }
    Some(Push {
        key,
        meta: meta.id.to_owned(),
        entry: pushed,
        waking,
        told: now,
        before,
        gone: false,
    })
}

fn told(entry: &DigestEntry, child: NodeRef<'_>, from: &impl View) -> Told {
    Told {
        binding: child.binding(),
        completed: reply_of(child, from).map(|(turn, _, _, _)| turn.clone()),
        pads: from.newest_pad(child.id),
        report: report_of(child, from).map(|report| report.id.clone()),
        entry: entry.clone(),
    }
}

fn farewells(book: &mut Book, from: &impl View) -> Vec<Push> {
    let stale: Vec<(String, String)> = book
        .told
        .keys()
        .filter(|key| {
            from.node(&key.1)
                .is_none_or(|node| node.parent != Some(key.0.as_str()))
        })
        .cloned()
        .collect();
    stale
        .into_iter()
        .filter_map(|key| farewell_key(book, key, from))
        .collect()
}

fn farewell_key(book: &mut Book, key: (String, String), from: &impl View) -> Option<Push> {
    let child_now = from.node(&key.1);
    if child_now.is_some_and(|node| node.parent == Some(key.0.as_str())) {
        return None;
    }
    let removed = book.told.remove(&key);
    let told = match removed {
        Ok(Some(told)) => told,
        Ok(None) => return None,
        Err(err) => {
            crate::log_failure("told", &format!("{}/{}: {err}", key.0, key.1));
            return None;
        }
    };
    book.forget(&key);
    if child_now.is_some() {
        return None;
    }
    let door = from
        .node(&key.0)
        .is_some_and(|node| node.kind == NodeKind::Workstream);
    let last = book.last_kind.remove(&key).unwrap_or(told.entry.kind);
    let quiet = book.hold_working && last == Kind::Working;
    (door && !matches!(told.entry.kind, Kind::Done | Kind::Error)).then(|| Push {
        meta: key.0.clone(),
        entry: told.entry.clone(),
        waking: !quiet,
        before: (None, Some(told.clone())),
        told,
        key,
        gone: true,
    })
}

fn repeats_report(child: NodeRef<'_>, meta: &str, from: &impl View, pushed: &DigestEntry) -> bool {
    if !child.is_end() {
        return false;
    }
    from.latest_message(child.id, meta).is_some_and(|message| {
        message.status != contracts::message::MessageStatus::Dropped && message.body == pushed.last
    })
}

fn entry(
    child: NodeRef<'_>,
    meta: &str,
    from: &impl View,
    after: Option<i64>,
    unheard: Option<&Reported>,
    news: bool,
    end: bool,
) -> (DigestEntry, Option<i64>) {
    let Some(status) = child.status else {
        unreachable!("the caller keeps only children that have a Status");
    };
    let told = from.latest_message(child.id, meta);
    let end = end && child.is_end();
    let final_reply = if end {
        reply_of(child, from)
    } else {
        final_text(child, from)
    }
    .filter(|(_, _, ended, _)| told.is_none_or(|message| message.at <= *ended));
    let last = match (told, end) {
        (Some(message), true) => message.body,
        (None, true) => final_reply
            .and_then(|(_, _, _, text)| text.lines().next())
            .unwrap_or(NO_FINDING),
        (Some(message), false) => message.body.lines().next().unwrap_or_default(),
        (None, false) => status.label.as_str(),
    };
    let last = if end {
        last
    } else {
        final_reply.map_or(last, |(_, _, _, text)| text.as_str())
    };
    let reported = unheard.map(|report| {
        let line = |text: &str| text.lines().next().unwrap_or_default().to_owned();
        let (result, then) = (line(&report.result), line(last));
        if then == result {
            result
        } else {
            format!("{result} (then: {then})")
        }
    });
    let last = reported.as_deref().unwrap_or(last);
    let answered = news && (final_reply.is_some() || reported.is_some());
    let stuck = (!end)
        .then(|| from.undelivered_of(child.id))
        .flatten()
        .map(|cause| format!("order not delivered: {cause}"));
    let earlier = if answered && stuck.is_some() {
        vec![first_line(last)]
    } else {
        Vec::new()
    };
    let answered = answered && stuck.is_none();
    let last = stuck.as_deref().unwrap_or(last);
    let continued = if end {
        continuation_of(child, meta, from)
    } else {
        None
    };
    let last = if final_reply.is_some() && last.lines().count() > 1 {
        format!("{}[cut]", last.lines().next().unwrap_or_default())
    } else {
        last.to_owned()
    };
    let todos = from.todos_of(child.id);
    let (pads, newest) = from.pads_after(child.id, after, PADS, PAD_NAME_BYTES, CUT);
    let entry = DigestEntry {
        name: child.name.to_owned(),
        kind: status.kind,
        link: child.link(from.project_key()),
        last: match continued {
            Some(note) => format!("{} {note}", cut(&last, END_LAST_BYTES - note.len() - 1)),
            None => cut(&last, if end { END_LAST_BYTES } else { LAST_BYTES }),
        },
        earlier,
        answered,
        todos,
        pads,
    };
    (
        fit(entry, if end { END_ENTRY_BYTES } else { ENTRY_BYTES }),
        newest,
    )
}

pub fn continuation_note(name: &str, id: &str) -> String {
    let name = cut(name, CONTINUATION_NAME_BYTES);
    format!("continued by {name} ({id})")
}

pub fn continuation_in(state: &DigestState, child: &DigestNode) -> Option<String> {
    continuation_of(NodeRef::from(child), child.parent.as_deref()?, state)
}

fn continuation_of(child: NodeRef<'_>, meta: &str, from: &impl View) -> Option<String> {
    let expected = format!("Continues {}", child.name);
    from.children(meta)
        .into_iter()
        .rev()
        .find(|other| {
            other.id != child.id
                && other.name.starts_with("Continues ")
                && expected.starts_with(other.name)
        })
        .map(|other| continuation_note(other.name, other.id))
}

fn last_event_at(child: NodeRef<'_>, meta: &str, from: &impl View) -> Option<i64> {
    let status = child.status?;
    if from.undelivered_of(child.id).is_some() && !child.is_end() {
        return None;
    }
    let told = from.latest_message(child.id, meta);
    if !child.is_end()
        && let Some(&(_, _, ended, _)) = final_text(child, from)
        && told.is_none_or(|message| message.at <= ended)
    {
        return Some(ended);
    }
    Some(told.map_or(status.since, |message| message.at))
}

fn aged(mut entry: DigestEntry, now: i64, at: Option<i64>) -> DigestEntry {
    let Some(at) = at else {
        return entry;
    };
    let minutes = now.saturating_sub(at).max(0) / 60_000;
    let age = match minutes {
        0 => "just now".to_owned(),
        1..=59 => format!("{minutes}m ago"),
        _ => format!("{}h ago", minutes / 60),
    };
    entry.last = format!("{} ({age})", entry.last.trim_end());
    fit(entry, ENTRY_BYTES)
}

fn report_of<'a>(child: NodeRef<'_>, from: &'a impl View) -> Option<&'a Reported> {
    let attempt = child.attempt?.to_string();
    from.report_of(child.id)
        .filter(|report| report.attempt == attempt)
}

fn final_text<'a>(
    child: NodeRef<'_>,
    from: &'a impl View,
) -> Option<&'a (String, i64, i64, String)> {
    if child.is_end() {
        return None;
    }
    reply_of(child, from)
}

fn reply_of<'a>(child: NodeRef<'_>, from: &'a impl View) -> Option<&'a (String, i64, i64, String)> {
    let text = from.completed_of(child.id)?;
    if !text.0.starts_with(&format!("{}:", child.attempt?)) {
        return None;
    }
    (!question_since(child, from, text.1)).then_some(text)
}

fn question_since(child: NodeRef<'_>, from: &impl View, started: i64) -> bool {
    from.latest_question_at(child.id)
        .is_some_and(|at| at >= started)
}

#[cfg(test)]
mod a5482e_tests;
#[cfg(test)]
mod a5482g_tests;
#[cfg(test)]
mod ax11208e_tests;
#[cfg(test)]
mod cne1_tests;
#[cfg(test)]
mod dtc7_tests;
#[cfg(test)]
mod ended_reply_tests;
#[cfg(test)]
mod link_tests;
#[cfg(test)]
mod reopen_tests;
#[cfg(test)]
mod sc12023_tests;
#[cfg(test)]
mod se12064a_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tw2_tests;
#[cfg(test)]
mod u7946_tests;

#[inline]
fn cost(column: usize) {
    #[cfg(test)]
    COST.with(|counts| counts.borrow_mut()[column] += 1);
    #[cfg(not(test))]
    let _ = column;
}

#[cfg(test)]
thread_local! {
    static COST: std::cell::RefCell<[usize; 7]> = const { std::cell::RefCell::new([0; 7]) };
}
