//! A pretend Claude Code: what roundup can see of the real one, played on the world's clock.
//!
//! The facts come from `spikes/hooks-state`, `crates/agents/tests/fixtures/inbox` and `crates/rup/tests/e2e/fake_claude.py`.

use crate::composer::{Composer, Key};
use crate::core::Terminal;
use crate::link::{Link, Packet};
use crate::model::{Hands, Model, Tool, Turn, Use};
use crate::process::{Process, flag, words};
use crate::stage::Stage;
use crate::town::{Act, Town};
use futures::StreamExt;
use futures::channel::{mpsc, oneshot};
use futures::future::{Either, join_all, select};
use futures::stream::FuturesUnordered;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io::Write as _;
use std::ops::Range;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::pin::pin;
use std::rc::Rc;
use std::time::Duration;

const VERSION: &str = "2.1.358";
/// Two equal notes in a row from one sender within this time are one note to Claude Code.
const REPEAT: Duration = Duration::from_secs(30);
/// How far the transcript is behind, in milliseconds. The documentation says that it lags, not by how much.
const TRANSCRIPT_LAG: Range<u64> = 5..200;
/// How long Claude Code takes to end after its exit keys, in milliseconds (docs/adr/0032: 0.6 to 2.1 s).
const EXIT: Range<u64> = 400..1900;
enum Input {
    Typed(String),
    Note {
        from: String,
        id: Value,
        content: String,
    },
}

struct Claude {
    model: Model,
    terminal: Rc<Terminal>,
    pid: i64,
    cwd: String,
    session: String,
    transcript: PathBuf,
    settings: Value,
    mode: String,
    queue: RefCell<VecDeque<Input>>,
    wake: RefCell<Option<oneshot::Sender<()>>>,
    escape: RefCell<Option<oneshot::Sender<()>>>,
    /// The last note that Claude Code took from each sender, and when.
    last_notes: RefCell<BTreeMap<String, (String, Duration)>>,
    last_line: RefCell<Value>,
    /// Transcript lines that the disk does not have yet.
    unwritten: RefCell<Vec<u8>>,
    unwritten_since: Cell<Option<Duration>>,
    wake_writer: RefCell<Option<oneshot::Sender<()>>>,
}

fn read_json(path: &str) -> Value {
    serde_json::from_slice(&fs::read(path).unwrap_or_else(|error| panic!("{path}: {error}")))
        .expect("a JSON file")
}

/// Plays one `claude` process from its start to its end.
pub async fn live(town: Rc<Town>, link: Link, said: mpsc::UnboundedReceiver<Packet>, hello: Value) {
    let args = words(&hello["args"]);
    let env = &hello["env"];
    let of = |name: &str| env[name].as_str().map(str::to_owned);
    let terminal = of("HC_TERMINAL_ID").expect("claude runs in a Terminal");
    // Gone when the power was lost while this program started.
    let Some(terminal) = town.core.terminal(&terminal) else {
        return;
    };
    let config = of("CLAUDE_CONFIG_DIR")
        .unwrap_or_else(|| format!("{}/.claude", of("HOME").unwrap_or_default()));
    let cwd = hello["cwd"].as_str().unwrap_or_default().to_owned();
    let resume = flag(&args, "--resume");
    let forks = args.contains(&"--fork-session");
    let session = resume
        .clone()
        .filter(|_| !forks)
        .unwrap_or_else(|| town.stage.uuid());
    let folder: String = cwd
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect();
    let folder = PathBuf::from(&config).join("projects").join(folder);
    fs::create_dir_all(&folder).expect("Claude Code's own folder");
    let settings = flag(&args, "--settings").map_or(Value::Null, |path| read_json(&path));
    let mode = if args.contains(&"--dangerously-skip-permissions") {
        "bypassPermissions".to_owned()
    } else {
        flag(&args, "--permission-mode").unwrap_or_else(|| "default".to_owned())
    };
    let agent = settings["env"]["ROUNDUP_AGENT_ID"]
        .as_str()
        .or(env["ROUNDUP_AGENT_ID"].as_str())
        .unwrap_or_default()
        .to_owned();
    let process = Process::new(&town.stage, link);
    let claude = Claude {
        model: Model::new(town, agent, process),
        transcript: folder.join(format!("{session}.jsonl")),
        terminal,
        pid: hello["pid"].as_i64().unwrap_or_default(),
        cwd,
        session,
        settings,
        mode,
        queue: RefCell::default(),
        wake: RefCell::default(),
        escape: RefCell::default(),
        last_notes: RefCell::default(),
        last_line: RefCell::new(Value::Null),
        unwritten: RefCell::default(),
        unwritten_since: Cell::default(),
        wake_writer: RefCell::default(),
    };
    let resumed = resume.filter(|id| {
        let known = folder.join(format!("{id}.jsonl")).exists();
        !known || claude.model.chance(claude.town().habits.refuses_resume)
    });
    let lives = async {
        if let Some(id) = resumed {
            claude.stage().pause(300..900).await;
            claude
                .terminal
                .print(&format!("No conversation found with session ID: {id}\r\n"));
            claude.model.process.leave(1).await;
        }
        claude.run(&args, &config).await;
    };
    // When the process is gone, everything it did stops with it.
    select(pin!(claude.model.process.hear(said)), pin!(lives)).await;
    if let Some(since) = claude.unwritten_since.get() {
        claude.town().forget(&claude.model.agent, since);
    }
}

impl Claude {
    fn stage(&self) -> &Rc<Stage> {
        &self.town().stage
    }

    fn town(&self) -> &Rc<Town> {
        &self.model.town
    }

    /// Runs what the settings have for a hook event, as Claude Code does: all at once, each with its time limit.
    /// Returns what each printed.
    async fn hook(&self, event: &str, extra: Value) -> Vec<Value> {
        let mut payload = json!({
            "session_id": self.session, "transcript_path": self.transcript, "cwd": self.cwd,
            "hook_event_name": event, "permission_mode": self.mode,
        });
        for (name, value) in extra.as_object().into_iter().flatten() {
            payload[name] = value.clone();
        }
        let groups = self.settings["hooks"][event]
            .as_array()
            .into_iter()
            .flatten();
        let hooks = groups.flat_map(|group| group["hooks"].as_array().into_iter().flatten());
        let runs = hooks.map(|hook| self.run_hook(hook, payload.to_string()));
        join_all(runs).await.into_iter().flatten().collect()
    }

    async fn run_hook(&self, hook: &Value, payload: String) -> Option<Value> {
        let command = hook["command"].as_str()?;
        let limit = hook["timeout"].as_u64().unwrap_or(600);
        let env = &self.settings["env"];
        self.model.hook(command, limit, env, payload).await
    }

    fn title(&self, busy: bool) {
        self.terminal.print(&format!(
            "\x1b]0;{} {}\x07",
            if busy { "\u{25d0}" } else { "\u{2733}" },
            "Claude Code"
        ));
    }

    async fn run(&self, args: &[&str], config: &str) {
        let slow = self.stage().chance(self.town().habits.slow_start);
        self.stage()
            .pause(if slow { 12_000..40_000 } else { 400..1500 })
            .await;
        let resumed = flag(args, "--resume").is_some();
        let inbox = match flag(args, "--messaging-socket-path") {
            Some(path) => Some(self.listen(&path, config).await),
            None => None,
        };
        let servers = flag(args, "--mcp-config")
            .map(|path| read_json(&path)["mcpServers"]["roundup"].clone());
        let life = async {
            let source = match (args.contains(&"--fork-session"), resumed) {
                (true, true) => "fork",
                (false, true) => "resume",
                (_, false) => "startup",
            };
            self.title(false);
            self.town().is_active(&self.model.agent);
            let context = self.hook("SessionStart", json!({"source": source})).await;
            self.take_context(&context);
            loop {
                let input = self.queue.borrow_mut().pop_front();
                match input {
                    Some(input) => {
                        self.turn(input).await;
                        self.town().is_active(&self.model.agent);
                    }
                    None => {
                        let (tell, woken) = oneshot::channel();
                        *self.wake.borrow_mut() = Some(tell);
                        let _ = woken.await;
                    }
                }
            }
        };
        let notes = async {
            match inbox {
                Some(inbox) => self.watch_inbox(inbox).await,
                None => futures::future::pending().await,
            }
        };
        let server = async {
            match servers {
                Some(server) if !server.is_null() => self.serve_tools(server).await,
                _ => futures::future::pending().await,
            }
        };
        let works = async { futures::join!(life, notes, server, self.write_transcript()) };
        select(pin!(works), pin!(self.watch_keys())).await;
        self.stage().pause(EXIT).await;
        self.flush();
        self.hook("SessionEnd", json!({"reason": "prompt_input_exit"}))
            .await;
        self.model.process.leave(0).await;
    }

    fn enqueue(&self, input: Input) {
        self.queue.borrow_mut().push_back(input);
        if let Some(wake) = self.wake.borrow_mut().take() {
            let _ = wake.send(());
        }
    }

    /// Stops the turn, if one runs.
    fn interrupt(&self) -> bool {
        let stop = self.escape.borrow_mut().take();
        stop.is_some_and(|stop| stop.send(()).is_ok())
    }

    /// Escape stops the turn. Ctrl+C stops the turn; with no turn it empties the line, and pressed again it ends Claude
    /// Code, which ends this.
    async fn watch_keys(&self) {
        let mut composer = Composer::new(self.terminal.keys());
        let mut leaving = false;
        loop {
            match composer.key().await {
                Key::Escape => drop(self.interrupt()),
                Key::CtrlC { .. } => {
                    if !self.interrupt() && std::mem::replace(&mut leaving, true) {
                        return;
                    }
                }
                Key::Enter(text) => {
                    leaving = false;
                    if !text.trim().is_empty() && !text.starts_with('/') {
                        self.enqueue(Input::Typed(text));
                    }
                }
            }
        }
    }

    async fn listen(&self, path: &str, config: &str) -> mpsc::UnboundedReceiver<UnixStream> {
        let calls = self.model.process.listen(path).await;
        let sessions = PathBuf::from(config).join("sessions");
        fs::create_dir_all(&sessions).expect("Claude Code's own folder");
        let about = json!({
            "pid": self.pid, "sessionId": self.session, "cwd": self.cwd, "version": VERSION, "peerProtocol": 1,
            "kind": "interactive", "messagingSocketPath": path,
        });
        let token = self.token();
        let key = json!({"peerToken": token});
        fs::write(
            sessions.join(format!("{}.{token}.key", self.pid)),
            key.to_string(),
        )
        .expect("a key");
        fs::write(
            sessions.join(format!("{}.json", self.pid)),
            about.to_string(),
        )
        .expect("a session");
        calls
    }

    fn token(&self) -> String {
        format!("token{}", self.pid)
    }

    async fn watch_inbox(&self, mut calls: mpsc::UnboundedReceiver<UnixStream>) {
        let mut readers = FuturesUnordered::new();
        loop {
            futures::select_biased! {
                stream = calls.next() => {
                    let Some(stream) = stream else { return };
                    let mut lines = self.stage().lines(stream);
                    readers.push(async move {
                        let parse = |line: Vec<u8>| serde_json::from_slice::<Value>(&line).unwrap_or_default();
                        if lines.next().await.map(parse).is_none_or(|auth| auth["token"] != self.token()) {
                            return;
                        }
                        while let Some(line) = lines.next().await {
                            self.take_note(&parse(line));
                        }
                    });
                }
                () = readers.select_next_some() => {}
            }
        }
    }

    /// Admits a note, unless it equals the last one of its sender and that was just now.
    fn take_note(&self, note: &Value) {
        let from = note["from"].as_str().unwrap_or_default().to_owned();
        let content = note["message"]["content"]
            .as_str()
            .unwrap_or_default()
            .to_owned();
        let now = self.stage().now();
        let mut last = self.last_notes.borrow_mut();
        if last
            .get(&from)
            .is_some_and(|(text, at)| *text == content && now < *at + REPEAT)
        {
            return;
        }
        last.insert(from.clone(), (content.clone(), now));
        drop(last);
        self.enqueue(Input::Note {
            from,
            id: note["msg_id"].clone(),
            content,
        });
    }

    fn record(&self, mut line: Value) {
        let uuid = self.stage().uuid();
        line["parentUuid"] = self.last_line.replace(uuid.clone().into());
        line["uuid"] = uuid.into();
        line["sessionId"] = self.session.clone().into();
        line["cwd"] = self.cwd.clone().into();
        line["version"] = VERSION.into();
        line["isSidechain"] = false.into();
        line["timestamp"] = timestamp(self.stage().world.borrow().clock().now_wall_ms()).into();
        let since = self.unwritten_since.get().unwrap_or(self.stage().now());
        self.unwritten_since.set(Some(since));
        self.unwritten
            .borrow_mut()
            .extend(format!("{line}\n").into_bytes());
        if let Some(wake) = self.wake_writer.borrow_mut().take() {
            let _ = wake.send(());
        }
    }

    /// The transcript follows what the model has by a moment, so a killed Claude Code can leave it short.
    async fn write_transcript(&self) {
        loop {
            let (tell, woken) = oneshot::channel();
            *self.wake_writer.borrow_mut() = Some(tell);
            if self.unwritten.borrow().is_empty() {
                let _ = woken.await;
            }
            self.stage().pause(TRANSCRIPT_LAG).await;
            self.flush();
        }
    }

    fn flush(&self) {
        self.unwritten_since.set(None);
        let lines = std::mem::take(&mut *self.unwritten.borrow_mut());
        if lines.is_empty() {
            return;
        }
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.transcript)
            .expect("a transcript");
        file.write_all(&lines).expect("a transcript");
        drop(file);
        self.stage()
            .world
            .borrow()
            .clock()
            .stamp(&self.transcript)
            .expect("a transcript");
    }

    /// What hooks add to the context, the model reads too.
    fn take_context(&self, printed: &[Value]) -> Vec<Act> {
        let added = printed
            .iter()
            .filter_map(|output| output["hookSpecificOutput"]["additionalContext"].as_str());
        added
            .flat_map(|text| self.model.read("in its context", text))
            .collect()
    }

    async fn turn(&self, input: Input) {
        let stage = self.stage();
        let prompt = stage.uuid();
        let mut acts = VecDeque::new();
        match input {
            Input::Typed(text) => {
                self.title(true);
                stage.pause(50..300).await;
                let printed = self
                    .hook(
                        "UserPromptSubmit",
                        json!({"prompt": text, "prompt_id": prompt}),
                    )
                    .await;
                self.record(json!({
                    "type": "user", "promptId": prompt, "message": {"role": "user", "content": text},
                    "permissionMode": self.mode,
                }));
                acts.extend(self.model.read("typed", &text));
                acts.extend(self.take_context(&printed));
            }
            Input::Note { from, id, content } => {
                self.title(true);
                if self.town().habits.notes_run_prompt_hook {
                    self.hook(
                        "UserPromptSubmit",
                        json!({"prompt": content, "prompt_id": prompt}),
                    )
                    .await;
                }
                let text = format!(
                    "Another Claude session sent a message:\n{content}\n\nThis came from another Claude session."
                );
                self.record(json!({
                    "type": "user", "promptId": prompt, "message": {"role": "user", "content": text}, "isMeta": true,
                    "origin": {"kind": "peer", "from": from, "msg_id": id}, "turnOrigin": "peer",
                    "permissionMode": self.mode,
                }));
                acts.extend(self.model.read("as a note", &content));
            }
        }
        let (tell, stopped) = oneshot::channel();
        *self.escape.borrow_mut() = Some(tell);
        match select(pin!(self.work(&prompt, acts)), stopped).await {
            Either::Left(_) => {}
            Either::Right(_) => {
                self.record(json!({
                    "type": "user", "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]},
                }));
                stage.pause(40..90).await;
                self.title(false);
                self.hook("Interrupt", json!({"prompt_id": prompt})).await;
            }
        }
    }

    async fn work(&self, prompt: &str, mut acts: VecDeque<Act>) {
        let stage = self.stage();
        let habits = self.town().habits;
        let mut turn = Turn::new();
        let hands = Prompted {
            claude: self,
            prompt,
        };
        let mut held = false;
        loop {
            stage.pause(800..6000).await;
            let Some(act) = acts.pop_front() else {
                if !held && stage.chance(habits.failed_turn) {
                    self.title(false);
                    self.hook(
                        "StopFailure",
                        json!({"prompt_id": prompt, "error": "api_error"}),
                    )
                    .await;
                    return;
                }
                self.record(json!({
                    "type": "assistant",
                    "message": {"role": "assistant", "content": [{"type": "text", "text": turn.words}], "stop_reason": "end_turn"},
                }));
                let said = json!({"prompt_id": prompt, "last_assistant_message": turn.words, "stop_hook_active": held});
                self.model.end(&mut turn);
                let printed = self.hook("Stop", said).await;
                let more = printed
                    .iter()
                    .find(|output| output["decision"] == "block")
                    .and_then(|output| output["reason"].as_str());
                match more {
                    Some(reason) => {
                        held = true;
                        acts.extend(self.model.read("at the end of its turn", reason));
                    }
                    None if self.take_queued(&mut acts) => {}
                    None => {
                        self.title(false);
                        return;
                    }
                }
                continue;
            };
            self.model.may_die().await;
            if stage.chance(habits.compacts) {
                self.hook("PreCompact", json!({"trigger": "auto"})).await;
                stage.pause(5000..20_000).await;
                let context = self
                    .hook("SessionStart", json!({"source": "compact"}))
                    .await;
                self.take_context(&context);
            }
            acts.extend(self.model.act(&hands, &mut turn, act).await);
            self.take_queued(&mut acts);
        }
    }

    /// What came while the model worked reaches it between two steps; whether there was anything.
    fn take_queued(&self, acts: &mut VecDeque<Act>) -> bool {
        let queued = self.queue.take();
        let any = !queued.is_empty();
        for input in queued {
            let (way, content, origin) = match input {
                Input::Typed(text) => ("typed", text, Value::Null),
                Input::Note { from, id, content } => {
                    let origin = json!({"kind": "peer", "from": from, "msg_id": id});
                    ("as a note", content, origin)
                }
            };
            self.record(json!({"type": "attachment", "attachment": {
                "type": "queued_command", "prompt": content, "commandMode": "prompt", "origin": origin,
            }}));
            acts.extend(self.model.read(way, &content));
        }
        any
    }

    /// Keeps roundup's MCP server running.
    async fn serve_tools(&self, server: Value) {
        let mut argv = vec![server["command"].as_str().unwrap_or_default()];
        argv.extend(words(&server["args"]));
        let mut env = self.settings["env"]
            .as_object()
            .cloned()
            .unwrap_or_default();
        env.extend(server["env"].as_object().cloned().unwrap_or_default());
        let client = json!({"name": "claude-code", "version": VERSION});
        self.model.serve_tools(&argv, &env.into(), client).await;
    }
}

/// Claude Code in the turn of one prompt.
struct Prompted<'a> {
    claude: &'a Claude,
    prompt: &'a str,
}

impl Prompted<'_> {
    fn about(&self, used: &Use) -> Value {
        let name = match &used.tool {
            Tool::Shell => "Bash".to_owned(),
            Tool::Roundup(name) => format!("mcp__roundup__{name}"),
        };
        json!({
            "prompt_id": self.prompt, "tool_name": name, "tool_use_id": format!("toolu_{}", used.id), "tool_input": used.input,
        })
    }
}

impl Hands for Prompted<'_> {
    async fn before(&self, used: &Use) -> Vec<Act> {
        let printed = self.claude.hook("PreToolUse", self.about(used)).await;
        self.claude.take_context(&printed)
    }

    async fn after(&self, used: &Use, response: Value) -> Vec<Act> {
        let mut about = self.about(used);
        about["tool_response"] = response;
        let printed = self.claude.hook("PostToolUse", about).await;
        self.claude.take_context(&printed)
    }
}

fn timestamp(wall_ms: u64) -> String {
    time::OffsetDateTime::from_unix_timestamp_nanos(i128::from(wall_ms) * 1_000_000)
        .ok()
        .and_then(|at| {
            at.format(&time::format_description::well_known::Rfc3339)
                .ok()
        })
        .expect("a time in this age")
}

#[cfg(test)]
mod tests;
