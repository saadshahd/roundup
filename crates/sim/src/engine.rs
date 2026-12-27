//! The agent programs that roundup can start, and which agent of a story runs on which.

use crate::core::Terminal;
use crate::link::{Link, Packet};
use crate::model::Model;
use crate::process::{Process, words};
use crate::town::Town;
use crate::{agy, claude, codex, opencode};
use clap::ValueEnum;
use futures::channel::{mpsc, oneshot};
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Engine {
    Claude,
    Codex,
    Opencode,
    Agy,
}

impl Engine {
    pub const ALL: [Self; 4] = [Self::Claude, Self::Codex, Self::Opencode, Self::Agy];

    /// The name of its program.
    pub const fn program(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Codex => "codex",
            Self::Opencode => "opencode",
            Self::Agy => "agy",
        }
    }

    pub fn play(
        town: &Rc<Town>,
        link: Link,
        said: mpsc::UnboundedReceiver<Packet>,
        hello: Value,
        program: &str,
    ) {
        let engine = Self::ALL
            .into_iter()
            .find(|engine| engine.program() == program)
            .unwrap_or_else(|| panic!("nobody plays {program:?}"));
        let own = Rc::clone(town);
        match engine {
            Self::Claude => town.stage.play(claude::live(own, link, said, hello)),
            Self::Codex => town.stage.play(codex::live(own, link, said, hello)),
            Self::Opencode => town.stage.play(opencode::live(own, link, said, hello)),
            Self::Agy => town.stage.play(agy::live(own, link, said, hello)),
        }
    }
}

/// Which engine each agent runs on: the first agent of the story takes the first, and so on; the last is for all others.
pub struct Team {
    engines: Vec<Engine>,
    given: RefCell<BTreeMap<String, Engine>>,
}

impl Team {
    pub fn new(engines: &[Engine]) -> Self {
        Self {
            engines: engines.to_vec(),
            given: RefCell::default(),
        }
    }

    pub fn of(&self, name: &str) -> Engine {
        let mut given = self.given.borrow_mut();
        let next = given.len().min(self.engines.len() - 1);
        *given.entry(name.to_owned()).or_insert(self.engines[next])
    }

    /// Asks for the agent's engine in a call that starts it. A story with Claude Code only names none, as most people
    /// do; roundup would give the child of another engine that engine.
    pub fn ask(&self, name: &str, call: &mut Value) {
        let engine = self.of(name);
        if self.engines != [Engine::Claude] {
            call["engine"] = match engine {
                Engine::Claude => "claude-code",
                other => other.program(),
            }
            .into();
        }
    }
}

/// How one program was started, for those that tell their state in OSC 7501.
pub struct Started {
    pub model: Model,
    pub terminal: Rc<Terminal>,
    pub args: Vec<String>,
    pub env: Value,
    pub cwd: String,
    app: &'static str,
}

impl Started {
    /// Nothing when the power was lost while this program started.
    pub fn new(town: &Rc<Town>, link: Link, hello: &Value, app: &'static str) -> Option<Self> {
        let env = hello["env"].clone();
        let of = |name: &str| env[name].as_str().unwrap_or_else(|| panic!("no {name}"));
        let terminal = town.core.terminal(of("HC_TERMINAL_ID"))?;
        let process = Process::new(&town.stage, link);
        let agent = of("ROUNDUP_AGENT_ID").to_owned();
        Some(Self {
            model: Model::new(Rc::clone(town), agent, process),
            terminal,
            args: words(&hello["args"])
                .into_iter()
                .map(str::to_owned)
                .collect(),
            cwd: hello["cwd"].as_str().unwrap_or_default().to_owned(),
            env,
            app,
        })
    }

    pub fn var(&self, name: &str) -> Option<&str> {
        self.env[name].as_str().filter(|value| !value.is_empty())
    }

    /// Tells the Terminal a state, and whatever fields come with it.
    pub fn state(&self, state: &str, more: &str) {
        self.terminal.print(&format!(
            "\x1b]7501;state={state}:app={}{more}\x1b\\",
            self.app
        ));
    }

    /// Takes the state back, of one part or of the whole program.
    pub fn clear(&self, id: Option<&str>) {
        let id = id.map_or(String::new(), |id| format!(":id={id}"));
        self.terminal
            .print(&format!("\x1b]7501;state=clear{id}\x1b\\"));
    }

    /// Runs a hook as a shell command and takes the JSON that it prints.
    pub async fn hook(&self, hook: &Value, payload: &Value) -> Option<Value> {
        let command = hook["command"].as_str()?;
        let limit = hook["timeout"].as_u64().unwrap_or(600);
        self.model
            .hook(command, limit, &json!({}), payload.to_string())
            .await
    }
}

/// Wakes the one who waits for it; a ring that no one waits for is kept for the next.
#[derive(Default)]
pub struct Bell {
    rung: Cell<bool>,
    waits: RefCell<Option<oneshot::Sender<()>>>,
}

impl Bell {
    pub fn ring(&self) {
        self.rung.set(true);
        if let Some(waits) = self.waits.borrow_mut().take() {
            let _ = waits.send(());
        }
    }

    pub fn quiet(&self) {
        self.rung.set(false);
    }

    pub async fn rings(&self) {
        while !self.rung.replace(false) {
            let (tell, told) = oneshot::channel();
            *self.waits.borrow_mut() = Some(tell);
            let _ = told.await;
        }
    }
}

#[cfg(test)]
pub mod tests;
