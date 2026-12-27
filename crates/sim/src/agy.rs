//! A pretend `agy` (Google's Antigravity CLI): what roundup can see of the real one, played on the world's clock.
//!
//! Its source is not public. The facts come from the recordings in `crates/agents/src/agy/recorded`; the rows A of
//! `CALIBRATION.md` say which behaviour has none.

use crate::composer::{Composer, Key};
use crate::engine::{Bell, Started};
use crate::link::{Link, Packet};
use crate::model::{Hands, Tool, Turn, Use};
use crate::process::{flag, words};
use crate::stage::Stage;
use crate::town::{Act, Town};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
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

const EXIT: Range<u64> = 50..500;
const PROMPT: &str = "--prompt-interactive=";

struct Agy {
    own: Started,
    hooks: Value,
    server: Value,
    conversation: String,
    folder: PathBuf,
    workspaces: Vec<String>,
    queue: RefCell<VecDeque<String>>,
    called: Bell,
    stopped: Bell,
    busy: Cell<bool>,
    begun: Cell<bool>,
}

fn read_json(path: &Path) -> Value {
    let text = fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    serde_json::from_slice(&text).expect("a JSON file")
}

/// Plays one `agy` process from its start to its end.
pub async fn live(town: Rc<Town>, link: Link, said: mpsc::UnboundedReceiver<Packet>, hello: Value) {
    let Some(own) = Started::new(&town, link, &hello, "antigravity") else {
        return;
    };
    let args: Vec<&str> = own.args.iter().map(String::as_str).collect();
    let resumes = flag(&args, "--conversation");
    let added = args.windows(2).filter(|pair| pair[0] == "--add-dir");
    let mut workspaces = vec![own.cwd.clone()];
    workspaces.extend(added.map(|pair| pair[1].to_owned()));
    let agents = Path::new(&workspaces[1]).join(".agents");
    let conversation = resumes.clone().unwrap_or_else(|| town.stage.uuid());
    let folder = Path::new(own.var("HOME").expect("a home"))
        .join(".gemini/antigravity-cli/brain")
        .join(&conversation);
    let tools = agents.join("plugins/roundup/mcp_config.json");
    let agy = Agy {
        hooks: read_json(&agents.join("hooks.json"))["roundup"].clone(),
        server: if tools.exists() {
            read_json(&tools)["mcpServers"]["roundup"].clone()
        } else {
            Value::Null
        },
        folder,
        conversation,
        workspaces,
        queue: RefCell::default(),
        called: Bell::default(),
        stopped: Bell::default(),
        busy: Cell::new(false),
        begun: Cell::new(false),
        own,
    };
    let forgets = resumes.is_some()
        && (!agy.folder.exists() || agy.own.model.chance(town.habits.refuses_resume));
    let lives = async {
        if forgets {
            agy.stage().pause(300..900).await;
            agy.own.terminal.print("conversation not found\r\n");
            agy.own.model.process.leave(1).await;
        }
        let brief = fs::read_to_string(agents.join("rules/roundup.md")).expect("roundup's rules");
        agy.own.model.instruct(&brief);
        agy.run().await;
    };
    select(pin!(agy.own.model.process.hear(said)), pin!(lives)).await;
}

/// What a turn tells its hooks.
struct Asked<'a> {
    agy: &'a Agy,
    text: &'a str,
}

impl Agy {
    fn stage(&self) -> &Rc<Stage> {
        &self.own.model.process.stage
    }

    fn transcript(&self) -> PathBuf {
        self.folder
            .join(".system_generated/logs/transcript_full.jsonl")
    }

    async fn run(&self) {
        let slow = self.stage().chance(self.own.model.town.habits.slow_start);
        let start = if slow { 12_000..40_000 } else { 400..2000 };
        self.stage().pause(start).await;
        self.own.state("idle", "");
        let prompt = self
            .own
            .args
            .iter()
            .find_map(|arg| arg.strip_prefix(PROMPT));
        if let Some(text) = prompt {
            self.enter(text.to_owned());
        }
        let turns = async {
            loop {
                let next = self.queue.borrow_mut().pop_front();
                match next {
                    Some(text) => self.turn(&text).await,
                    None => self.called.rings().await,
                }
            }
        };
        let tools = async {
            if let Some(command) = self.server["command"].as_str() {
                let mut argv = vec![command];
                argv.extend(words(&self.server["args"]));
                let client = json!({"name": "antigravity", "version": "1.6.1"});
                let model = &self.own.model;
                model.serve_tools(&argv, &self.server["env"], client).await;
            }
        };
        let works = async { futures::join!(turns, tools) };
        select(pin!(works), pin!(self.watch_keys())).await;
        self.stage().pause(EXIT).await;
        self.own.clear(None);
        self.own.model.process.leave(0).await;
    }

    fn enter(&self, text: String) {
        self.queue.borrow_mut().push_back(text);
        self.called.ring();
    }

    async fn watch_keys(&self) {
        let mut composer = Composer::new(self.own.terminal.keys());
        let mut leaving = false;
        loop {
            match composer.key().await {
                Key::Escape if self.busy.get() => self.stopped.ring(),
                Key::Escape | Key::CtrlC { draft: true } => {}
                Key::CtrlC { draft: false } if self.busy.get() => self.stopped.ring(),
                Key::CtrlC { draft: false } => {
                    if std::mem::replace(&mut leaving, true) {
                        return;
                    }
                }
                Key::Enter(text) => {
                    leaving = false;
                    if !text.trim().is_empty() && !text.starts_with('/') {
                        self.enter(text);
                    }
                }
            }
        }
    }

    fn record(&self, role: &str, text: &str) {
        let path = self.transcript();
        fs::create_dir_all(path.parent().expect("a folder")).expect("agy's own folder");
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .expect("a transcript");
        writeln!(file, "{}", json!({"role": role, "content": text})).expect("a transcript");
    }

    async fn turn(&self, text: &str) {
        self.busy.set(true);
        self.stopped.quiet();
        self.own.state("working", "");
        let work = self.work(text);
        if let Either::Right(_) = select(pin!(work), pin!(self.stopped.rings())).await {
            self.own.state("idle", "");
        }
        self.busy.set(false);
    }

    async fn work(&self, text: &str) {
        let (stage, model) = (self.stage(), &self.own.model);
        let hands = Asked { agy: self, text };
        if !self.begun.replace(true) {
            hands.hook("SessionStart", json!({})).await;
        }
        let mut call = 0;
        let mut execution = 0;
        hands.invoke(&mut call).await;
        self.record("user", text);
        let mut turn = Turn::new();
        let mut acts = VecDeque::from(model.read("typed", text));
        loop {
            stage.pause(800..6000).await;
            if let Some(act) = acts.pop_front() {
                model.may_die().await;
                acts.extend(model.act(&hands, &mut turn, act).await);
                hands.invoke(&mut call).await;
                continue;
            }
            let failed = execution == 0 && stage.chance(model.town.habits.failed_turn);
            let (reason, error) = if failed {
                ("ERROR", "RESOURCE_EXHAUSTED (code 429)")
            } else {
                model.end(&mut turn);
                self.record("model", &turn.words);
                ("NO_TOOL_CALL", "")
            };
            let words = BASE64.encode(&turn.words);
            self.own.state("done", &format!(":msg={words}"));
            let about = json!({
                "continuationActive": execution > 0, "executionNum": execution, "fullyIdle": true,
                "terminationReason": reason, "error": error,
            });
            let printed = hands.hook("Stop", about).await;
            let more = printed
                .iter()
                .find(|output| output["decision"] == "continue");
            let Some(reason) = more.and_then(|output| output["reason"].as_str()) else {
                return;
            };
            execution += 1;
            self.own.state("working", "");
            hands.invoke(&mut call).await;
            self.record("user", reason);
            acts.extend(model.read("at the end of its turn", reason));
        }
    }
}

impl Asked<'_> {
    /// Runs the hooks of an event all at once, each with its time limit, and returns what each printed.
    async fn hook(&self, event: &str, more: Value) -> Vec<Value> {
        let agy = self.agy;
        let mut payload = json!({
            "artifactDirectoryPath": agy.folder, "conversationId": agy.conversation, "cwd": agy.own.cwd,
            "hookEventName": event, "lastUserInput": self.text, "modelName": "gemini-pretend",
            "rootConversationId": agy.conversation, "transcriptPath": agy.transcript(), "workspacePaths": agy.workspaces,
        });
        for (name, value) in more.as_object().into_iter().flatten() {
            payload[name] = value.clone();
        }
        let entries = agy.hooks[event].as_array().into_iter().flatten();
        let hooks = entries.flat_map(|entry| match entry["hooks"].as_array() {
            Some(hooks) => hooks.iter().collect(),
            None => vec![entry],
        });
        let runs = hooks.map(|hook| agy.own.hook(hook, &payload));
        join_all(runs).await.into_iter().flatten().collect()
    }

    /// Tells the hooks that the model is about to be asked.
    async fn invoke(&self, call: &mut u32) {
        let about = json!({"invocationNum": *call, "initialNumSteps": *call * 5 + 1});
        *call += 1;
        self.hook("PreInvocation", about).await;
    }

    fn about(&self, used: &Use) -> Value {
        let (name, args) = match &used.tool {
            Tool::Shell => ("run_command", json!({"CommandLine": "cargo test"})),
            Tool::Roundup(name) => (
                "call_mcp_tool",
                json!({"ServerName": "roundup_roundup", "ToolName": name, "Arguments": used.input}),
            ),
        };
        json!({"toolCall": {"name": name, "args": args, "id": format!("call_{}", used.id)}})
    }
}

impl Hands for Asked<'_> {
    async fn before(&self, used: &Use) -> Vec<Act> {
        let printed = self.hook("PreToolUse", self.about(used)).await;
        let denied = printed.iter().find(|output| output["decision"] == "deny");
        assert!(denied.is_none(), "roundup denies a tool: {denied:?}");
        Vec::new()
    }

    async fn after(&self, used: &Use, _: Value) -> Vec<Act> {
        self.hook("PostToolUse", self.about(used)).await;
        Vec::new()
    }
}
