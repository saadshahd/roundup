//! A pretend OpenCode: what roundup can see of the real one, played on the world's clock.
//!
//! The facts come from `crates/agents/src/opencode/recorded` and from the public source of OpenCode; the rows O of
//! `CALIBRATION.md` name them. The plugin that roundup writes is not run, for that takes a JavaScript engine: this reads
//! its values out of the file and does what it says (`crates/agents/src/opencode/launch.rs`, `plugin_script`).

use crate::composer::{Composer, Key};
use crate::engine::{Bell, Started};
use crate::link::{Link, Packet};
use crate::model::{Hands, Tool, Turn, Use};
use crate::process::{flag, words};
use crate::stage::Stage;
use crate::town::{Act, Town};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use futures::StreamExt;
use futures::channel::mpsc;
use futures::future::{Either, select};
use futures::lock::Mutex;
use futures::stream::FuturesUnordered;
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs;
use std::ops::Range;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

/// How long after its start OpenCode has the plugin, and then how long until it sends the text of `--prompt`.
const PLUGIN: Range<u64> = 400..1500;
const CATALOG: Range<u64> = 100..1500;
const EXIT: Range<u64> = 50..500;
/// Escape stops the turn when it is pressed twice within this time.
const TWICE: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, PartialEq)]
enum Delivery {
    /// Reaches the model before its next step.
    Steer,
    /// Waits until the work before it is done.
    Queue,
}

impl Delivery {
    const fn name(self) -> &'static str {
        match self {
            Self::Steer => "steer",
            Self::Queue => "queue",
        }
    }
}

/// What roundup's plugin has in it.
struct Plugin {
    /// Where it listens.
    socket: Option<String>,
    /// How the ids of its own prompts begin.
    own: String,
    rup: String,
    agent: String,
    attempt: String,
    /// `last` and `session` in its code.
    last: RefCell<Option<String>>,
    session: RefCell<Option<String>>,
}

impl Plugin {
    /// Reads the values; a plugin that is written otherwise than when this was made has to be read again by a person.
    fn read(folder: &str) -> Self {
        let path = Path::new(folder).join("index.js");
        let code = fs::read_to_string(&path).expect("roundup's plugin");
        for line in [
            "if (typeof event?.messageID === \"string\" && event.messageID.startsWith(OWN)) return;",
            "if (!text || text === last) return;",
            "const sessionID = session ?? request.session;",
            "const id = `${OWN}${sessionID.slice(4)}_${request.id}`;",
            "ctx.session.prompt({ sessionID, id, text: request.text, delivery: \"queue\" });",
            "timeout: 5000,",
        ] {
            assert!(
                code.contains(line),
                "roundup's plugin no longer has: {line}"
            );
        }
        let after = |sign: &str| -> Value {
            let (_, rest) = code
                .split_once(sign)
                .unwrap_or_else(|| panic!("roundup's plugin no longer has: {sign}"));
            let mut values = serde_json::Deserializer::from_str(rest).into_iter();
            values.next().expect("a value").expect("a value in JSON")
        };
        let text = |sign: &str| after(sign).as_str().expect("a text").to_owned();
        let rup = text("spawnSync(");
        Self {
            socket: after("const SOCKET = ").as_str().map(str::to_owned),
            own: text("const OWN = "),
            agent: text(&format!("spawnSync({}, [\"signal\", ", json!(rup))),
            attempt: text("ROUNDUP_ATTEMPT: "),
            rup,
            last: RefCell::default(),
            session: RefCell::default(),
        }
    }
}

struct OpenCode {
    own: Started,
    config: Value,
    plugin: Plugin,
    data: Connection,
    session: RefCell<Option<String>>,
    /// The server has one thread, which stands still while the plugin waits for `rup`.
    thread: Mutex<()>,
    called: Bell,
    stopped: Bell,
    busy: Cell<bool>,
}

fn database(home: &Path) -> Connection {
    fs::create_dir_all(home).expect("OpenCode's own folder");
    let data = Connection::open(home.join("opencode.db")).expect("OpenCode's database");
    data.busy_timeout(Duration::ZERO).expect("a database");
    data.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;
         CREATE TABLE IF NOT EXISTS session_v2 (id TEXT PRIMARY KEY, directory TEXT NOT NULL, title TEXT,
             time_created INTEGER NOT NULL, time_updated INTEGER NOT NULL);
         CREATE TABLE IF NOT EXISTS session_message (seq INTEGER PRIMARY KEY, id TEXT UNIQUE NOT NULL,
             session_id TEXT NOT NULL, type TEXT NOT NULL, data TEXT NOT NULL);
         CREATE TABLE IF NOT EXISTS session_inbox (enqueued_seq INTEGER PRIMARY KEY AUTOINCREMENT,
             id TEXT UNIQUE NOT NULL, session_id TEXT NOT NULL, delivery TEXT NOT NULL, payload TEXT NOT NULL);",
    )
    .expect("OpenCode's tables");
    data
}

/// Plays one `opencode` process, with its server, from its start to its end.
pub async fn live(town: Rc<Town>, link: Link, said: mpsc::UnboundedReceiver<Packet>, hello: Value) {
    let Some(own) = Started::new(&town, link, &hello, "opencode") else {
        return;
    };
    let config: Value = own
        .var("OPENCODE_CONFIG_CONTENT")
        .map(|text| serde_json::from_str(text).expect("a configuration in JSON"))
        .expect("roundup's configuration");
    let home = own.var("XDG_DATA_HOME").map_or_else(
        || Path::new(own.var("HOME").expect("a home")).join(".local/share"),
        PathBuf::from,
    );
    let opencode = OpenCode {
        plugin: Plugin::read(config["plugin"][0].as_str().expect("roundup's plugin")),
        config,
        data: database(&home.join("opencode")),
        session: RefCell::default(),
        thread: Mutex::new(()),
        called: Bell::default(),
        stopped: Bell::default(),
        busy: Cell::new(false),
        own,
    };
    let lives = opencode.run();
    select(pin!(opencode.own.model.process.hear(said)), pin!(lives)).await;
}

impl OpenCode {
    fn stage(&self) -> &Rc<Stage> {
        &self.own.model.process.stage
    }

    fn id(&self, kind: &str) -> String {
        format!("{kind}_{}", &self.stage().uuid().replace('-', "")[..26])
    }

    fn now(&self) -> i64 {
        self.stage().world.borrow().clock().now_wall_ms() as i64
    }

    async fn run(&self) {
        let town = &self.own.model.town;
        let args: Vec<&str> = self.own.args.iter().map(String::as_str).collect();
        let resumes = flag(&args, "--session");
        let slow = self.stage().chance(town.habits.slow_start);
        let start = if slow { 12_000..40_000 } else { 100..800 };
        self.stage().pause(start).await;
        if let Some(id) = resumes {
            let forgets = self.own.model.chance(town.habits.refuses_resume);
            if forgets || !self.has("session_v2", &id) {
                let line = format!("Session not found: {id}\r\n");
                self.own.terminal.print(&line);
                self.own.model.process.leave(1).await;
            }
            *self.session.borrow_mut() = Some(id);
        }
        for path in words(&self.config["instructions"]) {
            let brief = fs::read_to_string(path).expect("roundup's instructions");
            self.own.model.instruct(&brief);
        }
        self.own.state("idle", "");
        self.stage().pause(PLUGIN).await;
        let calls = match &self.plugin.socket {
            Some(path) => Some(self.listen(path).await),
            None => None,
        };
        let first = async {
            self.stage().pause(CATALOG).await;
            if let Some(text) = flag(&args, "--prompt") {
                self.enter(&text).await;
            }
        };
        let turns = async {
            loop {
                // What waits in the database from an earlier life stays there until something new comes.
                self.called.rings().await;
                self.drain().await;
            }
        };
        let notes = async {
            match calls {
                Some(calls) => self.serve(calls).await,
                None => futures::future::pending().await,
            }
        };
        let tools = async {
            let argv = words(&self.config["mcp"]["servers"]["roundup"]["command"]);
            if !argv.is_empty() {
                let client = json!({"name": "opencode", "version": "2.5.1"});
                self.own.model.serve_tools(&argv, &json!({}), client).await;
            }
        };
        let works = async { futures::join!(first, turns, notes, tools) };
        select(pin!(works), pin!(self.watch_keys())).await;
        self.own.clear(None);
        self.stage().pause(EXIT).await;
        self.own.model.process.leave(0).await;
    }

    async fn listen(&self, path: &str) -> mpsc::UnboundedReceiver<UnixStream> {
        drop(fs::remove_file(path));
        let calls = self.own.model.process.listen(path).await;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600)).expect("a socket");
        calls
    }

    async fn watch_keys(&self) {
        let mut composer = Composer::new(self.own.terminal.keys());
        let mut escaped = None;
        let mut sends = FuturesUnordered::new();
        loop {
            let key = {
                let key = pin!(composer.key());
                let sent = async {
                    while sends.next().await.is_some() {}
                    futures::future::pending::<()>().await;
                };
                match select(key, pin!(sent)).await {
                    Either::Left((key, _)) => key,
                    Either::Right(_) => unreachable!("this never ends"),
                }
            };
            match key {
                Key::Escape => {
                    let now = self.stage().now();
                    if self.busy.get() && escaped.is_some_and(|at| now < at + TWICE) {
                        self.stopped.ring();
                    }
                    escaped = Some(now);
                }
                Key::CtrlC { draft: true } => {}
                Key::CtrlC { draft: false } => return,
                Key::Enter(text) => match text.trim() {
                    "exit" | "quit" | ":q" => return,
                    "" => {}
                    command if command.starts_with('/') => {}
                    _ => sends.push(async move { self.enter(&text).await }),
                },
            }
        }
    }

    fn has(&self, table: &str, id: &str) -> bool {
        let query = format!("SELECT 1 FROM {table} WHERE id = ?1");
        let row = self.data.query_row(&query, [id], |_| Ok(()));
        row.optional().expect("OpenCode's database").is_some()
    }

    fn write(&self, statement: &str, values: &[&dyn rusqlite::ToSql]) {
        let done = self.data.execute(statement, values);
        done.expect("OpenCode's database");
    }

    /// The user's Enter, or `--prompt`.
    async fn enter(&self, text: &str) {
        let session = self.session.borrow().clone();
        let session = session.unwrap_or_else(|| {
            let id = self.id("ses");
            let now = self.now();
            self.write(
                "INSERT INTO session_v2 VALUES (?1, ?2, 'New session', ?3, ?3)",
                params![id, self.own.cwd, now],
            );
            *self.session.borrow_mut() = Some(id.clone());
            id
        });
        self.admit(&session, &self.id("msg"), text, Delivery::Steer)
            .await;
    }

    /// Takes a prompt: the plugin hears of it, then it is in the database, then OpenCode works on it.
    async fn admit(&self, session: &str, id: &str, text: &str, delivery: Delivery) {
        *self.plugin.session.borrow_mut() = Some(session.to_owned());
        if !id.starts_with(&self.plugin.own) && self.plugin.last.borrow().as_deref() != Some(text) {
            *self.plugin.last.borrow_mut() = Some(text.to_owned());
            self.signal(json!({
                "type": "chat.message", "input": {"sessionID": session},
                "output": {"message": {"role": "user"}, "parts": [{"type": "text", "text": text}]},
            }))
            .await;
        }
        if self.has("session_inbox", id) || self.has("session_message", id) {
            return;
        }
        self.write(
            "INSERT INTO session_inbox (id, session_id, delivery, payload) VALUES (?1, ?2, ?3, ?4)",
            params![id, session, delivery.name(), text],
        );
        self.write(
            "UPDATE session_v2 SET time_updated = ?2 WHERE id = ?1",
            params![session, self.now()],
        );
        self.called.ring();
    }

    /// The plugin tells roundup, and the server waits for that.
    async fn signal(&self, payload: Value) {
        let _still = self.thread.lock().await;
        let plugin = &self.plugin;
        let late = self.own.model.chance(self.own.model.town.habits.late_hook);
        let command = if late {
            "sleep 6; exec \"$@\""
        } else {
            "exec \"$@\""
        };
        let argv = [
            "sh",
            "-c",
            command,
            "sh",
            &plugin.rup,
            "signal",
            &plugin.agent,
        ];
        let env = json!({"ROUNDUP_ATTEMPT": plugin.attempt});
        let limit = Duration::from_secs(5);
        let process = &self.own.model.process;
        drop(process.ask(&argv, &env, payload.to_string(), limit).await);
    }

    /// Answers those who write to the plugin's socket.
    async fn serve(&self, mut calls: mpsc::UnboundedReceiver<UnixStream>) {
        let mut answers = FuturesUnordered::new();
        loop {
            futures::select_biased! {
                stream = calls.next() => {
                    let Some(stream) = stream else { return };
                    let out = self.stage().write(stream.try_clone().expect("a socket"));
                    let mut lines = self.stage().lines(stream);
                    answers.push(async move {
                        if let Some(line) = lines.next().await {
                            let reply = self.deliver(&line).await;
                            drop(out.unbounded_send(format!("{reply}\n").into_bytes()));
                        }
                    });
                }
                () = answers.select_next_some() => {}
            }
        }
    }

    async fn deliver(&self, line: &[u8]) -> Value {
        drop(self.thread.lock().await);
        let request: Value = serde_json::from_slice(line).unwrap_or_default();
        let known = self.plugin.session.borrow().clone();
        let session = known.or_else(|| request["session"].as_str().map(str::to_owned));
        let Some(session) = session.filter(|id| id.starts_with("ses_")) else {
            return json!({"ok": false, "error": "no session"});
        };
        let (Some(number), Some(text)) = (request["id"].as_i64(), request["text"].as_str()) else {
            return json!({"ok": false, "error": "bad request"});
        };
        if !self.has("session_v2", &session) {
            return json!({"ok": false, "error": "Session not found"});
        }
        let id = format!("{}{}_{number}", self.plugin.own, &session[4..]);
        self.admit(&session, &id, text, Delivery::Queue).await;
        json!({"ok": true, "id": id})
    }

    /// Moves what waits into the conversation: all that steers, or else, between two pieces of work, one that queued.
    fn promote(&self, session: &str, between: bool) -> Vec<Act> {
        let waiting = |delivery: Delivery, most: i64| -> Vec<(String, String)> {
            let mut query = self
                .data
                .prepare("SELECT id, payload FROM session_inbox WHERE session_id = ?1 AND delivery = ?2 ORDER BY enqueued_seq LIMIT ?3")
                .expect("OpenCode's database");
            let rows = query.query_map(params![session, delivery.name(), most], |row| {
                Ok((row.get(0)?, row.get(1)?))
            });
            let rows = rows.expect("OpenCode's database");
            rows.collect::<Result<_, _>>().expect("OpenCode's database")
        };
        let mut found = waiting(Delivery::Steer, -1);
        if found.is_empty() && between {
            found = waiting(Delivery::Queue, 1);
        }
        let mut acts = Vec::new();
        for (id, text) in found {
            let change = self.data.unchecked_transaction().expect("a transaction");
            self.write("DELETE FROM session_inbox WHERE id = ?1", params![id]);
            self.say(&id, session, "user", &text);
            change.commit().expect("OpenCode's database");
            let own = id.starts_with(&self.plugin.own);
            let way = if own { "through its plugin" } else { "typed" };
            acts.extend(self.own.model.read(way, &text));
        }
        acts
    }

    fn say(&self, id: &str, session: &str, kind: &str, text: &str) {
        self.write(
            "INSERT INTO session_message (id, session_id, type, data) VALUES (?1, ?2, ?3, ?4)",
            params![id, session, kind, json!({"text": text}).to_string()],
        );
    }

    fn waits(&self, session: &str) -> bool {
        let count = self.data.query_row(
            "SELECT count(*) FROM session_inbox WHERE session_id = ?1",
            [session],
            |row| row.get::<_, i64>(0),
        );
        count.expect("OpenCode's database") > 0
    }

    /// Works until nothing waits.
    async fn drain(&self) {
        let Some(session) = self.plugin.session.borrow().clone() else {
            return;
        };
        if !self.waits(&session) {
            return;
        }
        self.busy.set(true);
        self.stopped.quiet();
        let title = format!(":title={}", BASE64.encode("New session"));
        self.own.state("working", &title);
        self.own.state("working", &format!(":id={session}{title}"));
        let work = async {
            loop {
                self.stage().pause(20..200).await;
                let acts = self.promote(&session, true);
                self.work(&session, acts.into()).await;
                if !self.waits(&session) {
                    return;
                }
            }
        };
        if let Either::Right(_) = select(pin!(work), pin!(self.stopped.rings())).await {
            // What still waits then stays in the database until something new comes.
            self.called.quiet();
        }
        self.busy.set(false);
        self.own.clear(Some(&session));
        self.own.state("idle", "");
    }

    async fn work(&self, session: &str, mut acts: VecDeque<Act>) {
        let model = &self.own.model;
        let mut turn = Turn::new();
        loop {
            self.stage().pause(800..6000).await;
            if let Some(act) = acts.pop_front() {
                model.may_die().await;
                acts.extend(model.act(self, &mut turn, act).await);
                acts.extend(self.promote(session, false));
                continue;
            }
            let more = self.promote(session, false);
            if !more.is_empty() {
                acts.extend(more);
                continue;
            }
            if self.stage().chance(model.town.habits.failed_turn) {
                return;
            }
            self.say(&self.id("msg"), session, "assistant", &turn.words);
            model.end(&mut turn);
            return;
        }
    }

    async fn tool(&self, kind: &str, used: &Use) {
        if matches!(used.tool, Tool::Shell) {
            let payload = json!({"type": kind, "tool": "shell", "status": "completed", "directory": self.own.cwd});
            self.signal(payload).await;
        }
    }
}

impl Hands for OpenCode {
    async fn before(&self, used: &Use) -> Vec<Act> {
        self.tool("tool.execute.before", used).await;
        Vec::new()
    }

    async fn after(&self, used: &Use, _: Value) -> Vec<Act> {
        self.tool("tool.execute.after", used).await;
        Vec::new()
    }
}
