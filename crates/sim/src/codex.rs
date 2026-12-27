//! A pretend Codex: what roundup can see of the real one, played on the world's clock.
//!
//! The facts come from `crates/agents/src/codex/recorded` and from the public source of Codex; the rows C of
//! `CALIBRATION.md` name them.

use crate::composer::{Composer, Key};
use crate::engine::{Bell, Started};
use crate::link::{Link, Packet};
use crate::model::{Hands, Tool, Turn, Use};
use crate::process::words;
use crate::stage::Stage;
use crate::town::{Act, Town};
use futures::StreamExt;
use futures::channel::mpsc;
use futures::future::{Either, join_all, select};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::rc::Rc;

/// From Enter until the turn takes more text, in milliseconds; what is entered in between is a turn of its own.
const OPENING: Range<u64> = 5..40;
/// Codex gives a stopped turn 100 ms to end.
const STOPPING: Range<u64> = 10..100;
const EXIT: Range<u64> = 50..500;
const MOO: &str = "export PLUGIN_ROOT=\"$ROUNDUP_MOO_ROOT/";

struct Codex {
    own: Started,
    config: Value,
    session: String,
    rollout: PathBuf,
    /// Texts that each become a turn.
    queue: RefCell<VecDeque<String>>,
    /// Texts entered during a turn, which its model gets before its next step.
    steers: RefCell<VecDeque<String>>,
    /// Texts that were waiting when a turn was stopped, now back in the prompt line.
    restored: RefCell<String>,
    /// In the history, but no turn has run on it yet.
    unread: RefCell<Vec<String>>,
    called: Bell,
    stopped: Bell,
    busy: Cell<bool>,
    takes_steers: Cell<bool>,
    /// Escape sends the texts that wait at once, as one new turn; Ctrl+C gives them back.
    resend: Cell<bool>,
    begun: Cell<bool>,
    /// The state done or error is shown, and nobody has touched the Terminal since.
    unseen: Cell<bool>,
}

/// Puts one `-c key=value` into the settings.
fn merge(into: &mut Value, from: Value) {
    match (into, from) {
        (Value::Object(into), Value::Object(from)) => {
            for (name, value) in from {
                merge(into.entry(name).or_insert(Value::Null), value);
            }
        }
        (into, from) => *into = from,
    }
}

fn settings(args: &[String]) -> Value {
    let mut config = json!({});
    for pair in args.windows(2).filter(|pair| pair[0] == "-c") {
        let (name, value) = pair[1].split_once('=').expect("a setting is key=value");
        // A value that is no TOML is a string to Codex.
        let read =
            toml::from_str(&format!("{name}={value}")).unwrap_or_else(|_| json!({ name: value }));
        merge(&mut config, read);
    }
    config
}

fn find(folder: &Path, session: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(folder).ok()?;
    entries
        .flatten()
        .map(|entry| entry.path())
        .find_map(|path| {
            if path.is_dir() {
                return find(&path, session);
            }
            let name = path.file_name()?.to_str()?;
            name.ends_with(&format!("-{session}.jsonl")).then_some(path)
        })
}

/// Plays one `codex` process from its start to its end.
pub async fn live(town: Rc<Town>, link: Link, said: mpsc::UnboundedReceiver<Packet>, hello: Value) {
    let Some(own) = Started::new(&town, link, &hello, "codex") else {
        return;
    };
    let home = own.var("CODEX_HOME").map_or_else(
        || Path::new(own.var("HOME").expect("a home")).join(".codex"),
        PathBuf::from,
    );
    let resumes = (own.args[0] == "resume").then(|| own.args[1].clone());
    let known = resumes
        .as_ref()
        .and_then(|id| find(&home.join("sessions"), id));
    let forgets =
        resumes.is_some() && (known.is_none() || own.model.chance(town.habits.refuses_resume));
    let session = resumes.unwrap_or_else(|| town.stage.uuid());
    let rollout = known.unwrap_or_else(|| {
        let now = town.stage.world.borrow().clock().now_wall_ms() / 1000;
        let day = time::OffsetDateTime::from_unix_timestamp(now as i64).expect("a time");
        let (date, clock) = (day.date(), day.time());
        let (hour, minute, second) = clock.as_hms();
        home.join("sessions")
            .join(date.to_string().replace('-', "/"))
            .join(format!(
                "rollout-{date}T{hour:02}-{minute:02}-{second:02}-{session}.jsonl"
            ))
    });
    let codex = Codex {
        config: settings(&own.args),
        own,
        session,
        rollout,
        queue: RefCell::default(),
        steers: RefCell::default(),
        restored: RefCell::default(),
        unread: RefCell::default(),
        called: Bell::default(),
        stopped: Bell::default(),
        busy: Cell::new(false),
        takes_steers: Cell::new(false),
        resend: Cell::new(false),
        begun: Cell::new(false),
        unseen: Cell::new(false),
    };
    let lives = async {
        if forgets {
            codex.stage().pause(300..900).await;
            let id = &codex.session;
            codex.own.terminal.print(&format!(
                "ERROR: No saved session found with ID {id}. Run `codex resume` without an ID to choose from existing sessions.\r\n"
            ));
            codex.own.model.process.leave(1).await;
        }
        codex.run().await;
    };
    select(pin!(codex.own.model.process.hear(said)), pin!(lives)).await;
}

impl Codex {
    fn stage(&self) -> &Rc<Stage> {
        &self.own.model.process.stage
    }

    /// Runs the hooks of an event all at once, each with its time limit, and returns what each printed.
    async fn hook(&self, event: &str, more: Value) -> Vec<Value> {
        let mut payload = json!({
            "session_id": self.session, "transcript_path": self.rollout, "cwd": self.own.cwd,
            "hook_event_name": event, "model": "gpt-pretend", "permission_mode": "default",
        });
        merge(&mut payload, more);
        let groups = self.config["hooks"][event].as_array().into_iter().flatten();
        let hooks = groups.flat_map(|group| group["hooks"].as_array().into_iter().flatten());
        // Those of the moo plugins start node programs, which carry no order; no pretend agent runs them.
        let own = |hook: &&Value| {
            !hook["command"]
                .as_str()
                .is_some_and(|run| run.starts_with(MOO))
        };
        let runs = hooks.filter(own).map(|hook| self.own.hook(hook, &payload));
        join_all(runs).await.into_iter().flatten().collect()
    }

    fn take_context(&self, printed: &[Value]) -> Vec<Act> {
        let added = printed
            .iter()
            .filter_map(|output| output["hookSpecificOutput"]["additionalContext"].as_str());
        added
            .flat_map(|text| self.own.model.read("in its context", text))
            .collect()
    }

    async fn run(&self) {
        let slow = self.stage().chance(self.own.model.town.habits.slow_start);
        let start = if slow { 12_000..40_000 } else { 300..1500 };
        self.stage().pause(start).await;
        if let Some(brief) = self.config["developer_instructions"].as_str() {
            self.own.model.instruct(brief);
        }
        self.own.state("idle", "");
        if let Some(at) = self.own.args.iter().position(|arg| arg == "--") {
            self.enter(self.own.args[at + 1..].join(" "));
        }
        let turns = async {
            loop {
                let next = self.queue.borrow_mut().pop_front();
                match next {
                    Some(text) => self.turn(text).await,
                    None => self.called.rings().await,
                }
            }
        };
        let server = &self.config["mcp_servers"]["roundup"];
        let tools = async {
            if let Some(command) = server["command"].as_str() {
                let mut argv = vec![command];
                argv.extend(words(&server["args"]));
                let client = json!({"name": "codex-mcp-client", "version": "0"});
                let model = &self.own.model;
                model.serve_tools(&argv, &server["env"], client).await;
            }
        };
        let works = async { futures::join!(turns, tools) };
        select(pin!(works), pin!(self.watch_keys())).await;
        self.stage().pause(EXIT).await;
        self.own.clear(None);
        self.own.model.process.leave(0).await;
    }

    fn enter(&self, text: String) {
        if self.takes_steers.get() {
            self.steers.borrow_mut().push_back(text);
        } else {
            self.queue.borrow_mut().push_back(text);
            self.called.ring();
        }
    }

    /// The first key or paste after a turn is over turns its state from done or error to idle.
    async fn watch_keys(&self) {
        let mut typed = self.own.terminal.keys();
        let (forward, keys) = mpsc::unbounded();
        let looks = async {
            while let Some(bytes) = typed.next().await {
                if !matches!(&bytes[..], b"\x1b[I" | b"\x1b[O") && self.unseen.take() {
                    self.own.state("idle", "");
                }
                // The composer lives as long as this one.
                let _ = forward.unbounded_send(bytes);
            }
            std::future::pending::<()>().await;
        };
        select(pin!(looks), pin!(self.take_keys(keys))).await;
    }

    async fn take_keys(&self, keys: mpsc::UnboundedReceiver<Vec<u8>>) {
        let mut composer = Composer::new(keys);
        loop {
            let key = composer.key().await;
            let restored = self.restored.take();
            match key {
                Key::Escape => {
                    self.restored.replace(restored);
                    self.resend.set(!self.steers.borrow().is_empty());
                    self.stop();
                }
                Key::CtrlC { draft } if draft || !restored.is_empty() => {}
                Key::CtrlC { .. } if self.busy.get() => {
                    self.resend.set(false);
                    self.stop();
                }
                Key::CtrlC { .. } => return,
                Key::Enter(text) => {
                    let text = restored + &text;
                    match text.trim() {
                        "/quit" | "/exit" => return,
                        "" => {}
                        command if command.starts_with('/') => {}
                        _ => self.enter(text),
                    }
                }
            }
        }
    }

    fn stop(&self) {
        if self.busy.get() {
            self.stopped.ring();
        }
    }

    fn record(&self, role: &str, text: &str) {
        fs::create_dir_all(self.rollout.parent().expect("a folder")).expect("Codex's own folder");
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.rollout)
            .expect("a rollout");
        let line = json!({"type": "response_item", "payload": {
            "type": "message", "role": role, "content": [{"type": "input_text", "text": text}],
        }});
        writeln!(file, "{line}").expect("a rollout");
    }

    /// Takes a text into the turn: the hook hears of it before the history has it.
    async fn admit(&self, turn: &str, text: &str) -> Vec<Act> {
        let about = json!({"turn_id": turn, "prompt": text});
        let printed = self.hook("UserPromptSubmit", about).await;
        self.record("user", text);
        self.take_context(&printed)
    }

    async fn turn(&self, text: String) {
        self.busy.set(true);
        self.stopped.quiet();
        let work = async {
            self.stage().pause(OPENING).await;
            self.takes_steers.set(true);
            self.unseen.set(false);
            self.own.state("working", "");
            self.work(&text).await
        };
        let state = match select(pin!(work), pin!(self.stopped.rings())).await {
            Either::Left((state, _)) => state,
            Either::Right(_) => {
                self.stage().pause(STOPPING).await;
                let waiting: Vec<String> = self.steers.take().into();
                if self.resend.take() {
                    self.queue.borrow_mut().push_front(waiting.join("\n"));
                    self.called.ring();
                } else {
                    let waiting = waiting.into_iter().chain(self.queue.take());
                    self.restored
                        .replace(waiting.collect::<Vec<_>>().join("\n"));
                }
                "idle"
            }
        };
        self.takes_steers.set(false);
        self.busy.set(false);
        self.unseen.set(state != "idle");
        self.own.state(state, "");
    }

    /// Plays the turn; returns the state that it ends in.
    async fn work(&self, text: &str) -> &'static str {
        let (stage, model) = (self.stage(), &self.own.model);
        let habits = model.town.habits;
        let id = stage.uuid();
        let hands = InTurn {
            codex: self,
            id: &id,
        };
        let mut turn = Turn::new();
        let mut acts = VecDeque::new();
        let mut held = false;
        if !self.begun.replace(true) {
            let resumed = self.own.args[0] == "resume";
            let source = if resumed { "resume" } else { "startup" };
            let printed = self.hook("SessionStart", json!({"source": source})).await;
            acts.extend(self.take_context(&printed));
        }
        let context = self.admit(&id, text).await;
        for old in self.unread.take() {
            acts.extend(model.read("typed", &old));
        }
        acts.extend(model.read("typed", text));
        acts.extend(context);
        loop {
            stage.pause(800..6000).await;
            if let Some(act) = acts.pop_front() {
                model.may_die().await;
                acts.extend(model.act(&hands, &mut turn, act).await);
                acts.extend(self.take_steers(&id).await);
                continue;
            }
            let more = self.take_steers(&id).await;
            if !more.is_empty() {
                acts.extend(more);
                continue;
            }
            if !held && stage.chance(habits.failed_turn) {
                self.takes_steers.set(false);
                let late = self.steers.take();
                for text in late {
                    self.admit(&id, &text).await;
                    self.unread.borrow_mut().push(text);
                }
                return "error";
            }
            model.end(&mut turn);
            self.record("assistant", &turn.words);
            let about = json!({"turn_id": id, "stop_hook_active": held, "last_assistant_message": turn.words});
            let printed = self.hook("Stop", about).await;
            let block = printed.iter().find(|output| output["decision"] == "block");
            if let Some(reason) = block.and_then(|output| output["reason"].as_str()) {
                held = true;
                self.record("user", reason);
                acts.extend(model.read("at the end of its turn", reason));
            } else if self.steers.borrow().is_empty() {
                return "done";
            }
        }
    }

    /// What was entered during the turn; the model reads it before its next step.
    async fn take_steers(&self, turn: &str) -> Vec<Act> {
        let mut acts = Vec::new();
        loop {
            let Some(text) = self.steers.borrow().front().cloned() else {
                return acts;
            };
            let context = self.admit(turn, &text).await;
            self.steers.borrow_mut().pop_front();
            acts.extend(self.own.model.read("typed", &text));
            acts.extend(context);
        }
    }
}

struct InTurn<'a> {
    codex: &'a Codex,
    id: &'a str,
}

impl InTurn<'_> {
    fn about(&self, used: &Use) -> Value {
        let name = match &used.tool {
            Tool::Shell => "Bash".to_owned(),
            Tool::Roundup(name) => format!("mcp__roundup__{name}"),
        };
        json!({"turn_id": self.id, "tool_name": name, "tool_use_id": format!("call_{}", used.id), "tool_input": used.input})
    }
}

impl Hands for InTurn<'_> {
    async fn before(&self, used: &Use) -> Vec<Act> {
        let printed = self.codex.hook("PreToolUse", self.about(used)).await;
        self.codex.take_context(&printed)
    }

    async fn after(&self, used: &Use, response: Value) -> Vec<Act> {
        let mut about = self.about(used);
        about["tool_response"] = response;
        let printed = self.codex.hook("PostToolUse", about).await;
        self.codex.take_context(&printed)
    }
}
